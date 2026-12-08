//! Native provider construction belongs to the shared model registry only.
use super::Backend;
use crate::core::processing::PrepStep;
use anyhow::{Result, ensure};
use ort::{
    environment::Environment,
    ep::{self, ExecutionProvider},
    session::Session,
    value::Tensor,
};
use std::path::{Path, PathBuf};

pub(super) struct NativeSession {
    // Declaration order matters: native readers close before releasing the lease.
    inner: Session,
    #[cfg(target_os = "macos")]
    cache: Option<crate::core::cache::compiled::Lease>,
    cache_detail: String,
}
impl std::ops::Deref for NativeSession {
    type Target = Session;
    fn deref(&self) -> &Session {
        &self.inner
    }
}
impl std::ops::DerefMut for NativeSession {
    fn deref_mut(&mut self) -> &mut Session {
        &mut self.inner
    }
}
impl NativeSession {
    pub fn cached(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.cache.is_some()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }
    pub fn invalidate(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(cache) = &mut self.cache {
            cache.invalidate();
        }
    }
}
#[cfg(target_os = "macos")]
/// Core ML compiles each model to a device-specific program; keep it between runs.
/// CPU sessions need no prepared copy now that the large aesthetic export ships
/// with its constants folded (see examples/fold_model.rs).
fn cached_model(
    path: &Path,
    kind: &str,
    root: Option<&PathBuf>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<crate::core::cache::compiled::Lease>> {
    let Some(root) = root else {
        return Ok(None);
    };
    // Only the verified, self-contained catalog exports are cacheable. An
    // arbitrary ONNX override may reference external weights outside this file.
    let Some(asset) = crate::core::model_assets::ALL
        .iter()
        .find(|a| path.file_name().is_some_and(|n| n == a.name))
    else {
        return Ok(None);
    };
    let started = std::time::Instant::now();
    ensure!(
        crate::core::model_assets::Inspector::default().verify(asset, path, &|| cancelled())?,
        "Custom model is not eligible for prepared-model caching"
    );
    let verified = started.elapsed();
    let runtime = super::runtime_path().ok_or_else(|| anyhow::anyhow!("Missing native runtime"))?;
    let system = std::fs::read("/System/Library/CoreServices/SystemVersion.plist")?;
    let recipe = format!(
        "mlprogram-all-fp32-v1:{kind}:{}:{}:{}",
        std::env::consts::ARCH,
        ort::info(),
        blake3::hash(&system)
    );
    let key = crate::core::cache::compiled::key(path, &runtime, &recipe, cancelled)?;
    let keyed = started.elapsed();
    let lease = crate::core::cache::compiled::Lease::acquire(
        crate::core::cache::compiled::Format::CoreMl,
        root,
        &key,
        kind,
        cancelled,
    )?;
    tracing::info!(
        model = kind,
        verify_millis = verified.as_millis() as u64,
        key_millis = (keyed - verified).as_millis() as u64,
        acquire_millis = (started.elapsed() - keyed).as_millis() as u64,
        reused = lease.reused,
        "prepared-model cache checked"
    );
    Ok(Some(lease))
}
// On Apple Silicon at 2–4 CPU threads, separate MatMul/Add kernels are faster
// for our BeIT aesthetic export. Other budgets/providers retain ORT defaults.
fn disabled_optimizers(kind: &str, backend: Backend, threads: usize) -> Option<&'static str> {
    (cfg!(all(target_os = "macos", target_arch = "aarch64"))
        && backend == Backend::Cpu
        && kind == "aesthetic"
        && (2..=4).contains(&threads))
    .then_some("MatMulAddFusion")
}
#[allow(clippy::too_many_arguments)]
fn build(
    environment: &Environment,
    path: &Path,
    kind: &str,
    threads: usize,
    backend: Backend,
    cache_config: Option<&PathBuf>,
    cancelled: &dyn Fn() -> bool,
    step: &dyn Fn(Backend, PrepStep),
) -> Result<NativeSession> {
    #[cfg(target_os = "macos")]
    let mut cache = None;
    let mut cache_detail = String::new();
    let _ = (&cache_config, &cancelled, &mut cache_detail);
    let mut builder = Session::builder(environment)?
        .with_intra_threads(threads)
        .map_err(|e| anyhow::anyhow!(e.to_string()))?
        .with_parallel_execution(false)
        .map_err(|e| anyhow::anyhow!(e.to_string()))?
        .with_intra_op_spinning(false)
        .map_err(|e| anyhow::anyhow!(e.to_string()))?
        .with_inter_op_spinning(false)
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    if let Some(optimizers) = disabled_optimizers(kind, backend, threads) {
        builder = builder
            .with_disabled_optimizers(optimizers)
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    }
    let provider = match backend {
        Backend::Cpu => None,
        #[cfg(target_os = "macos")]
        Backend::CoreMl => {
            let mut provider = ep::CoreML::default()
                .with_model_format(ep::coreml::ModelFormat::MLProgram)
                .with_compute_units(ep::coreml::ComputeUnits::All);
            ensure!(
                ep::CoreML::is_available()?,
                "Core ML is not included in this runtime"
            );
            step(backend, PrepStep::Checking);
            match cached_model(path, kind, cache_config, cancelled) {
                Ok(value) => cache = value,
                Err(error) => {
                    cache_detail = format!(" · Prepared-model cache unavailable: {error}")
                }
            }
            ensure!(!cancelled(), "Model preparation cancelled");
            if let Some(entry) = &cache {
                provider = provider.with_model_cache_dir(entry.path.display());
                cache_detail = if entry.reused {
                    " · Prepared model reused"
                } else {
                    " · Prepared model cached"
                }
                .into();
            }
            // DINO's export has four symbolic axes. One fixed image yields a
            // single Core ML partition; crop batches reuse this same session.
            // Same subject's whole photos have a session per orientation.
            use crate::core::subjects::Patches;
            let fixed = match kind {
                "dinov2" => Some((224, 224)),
                "dinov2_landscape" => Some(Patches::LANDSCAPE),
                "dinov2_portrait" => Some(Patches::PORTRAIT),
                _ => None,
            };
            // The person matching model's only symbolic axis is its batch.
            if kind == "person_reid" {
                builder = builder
                    .with_dimension_override("batch_size", 1)
                    .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            }
            if let Some((height, width)) = fixed {
                for (name, size) in [
                    ("batch_size", 1),
                    ("num_channels", 3),
                    ("height", i64::from(height)),
                    ("width", i64::from(width)),
                ] {
                    builder = builder
                        .with_dimension_override(name, size)
                        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
                }
            }
            Some(provider.build().error_on_failure())
        }
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        Backend::Cuda => {
            let provider = cuda();
            ensure!(
                ep::CUDA::is_available()?,
                "CUDA is not included in this runtime"
            );
            Some(provider.build().error_on_failure())
        }
        #[cfg(target_os = "windows")]
        Backend::DirectMl => {
            let provider = ep::DirectML::default();
            ensure!(
                ep::DirectML::is_available()?,
                "DirectML is not included in this runtime"
            );
            // DirectML requires sequential execution and disabled memory patterns.
            builder = builder
                .with_memory_pattern(false)
                .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            Some(provider.build().error_on_failure())
        }
        _ => anyhow::bail!("{} is not supported on this platform", backend.label()),
    };
    if let Some(provider) = provider {
        builder = builder
            .with_execution_providers([provider])
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    }
    ensure!(!cancelled(), "Model preparation cancelled");
    #[cfg(target_os = "macos")]
    let (cache_used, reused) = (
        cache.is_some(),
        cache.as_ref().is_some_and(|entry| entry.reused),
    );
    #[cfg(not(target_os = "macos"))]
    let (cache_used, reused) = (false, false);
    step(
        backend,
        match backend {
            Backend::Cpu => PrepStep::Loading,
            _ if reused => PrepStep::Reusing,
            _ => PrepStep::Compiling,
        },
    );
    let session = match builder.commit_from_file(path) {
        Ok(session) => session,
        Err(error) => {
            #[cfg(target_os = "macos")]
            if let Some(entry) = &mut cache {
                entry.invalidate();
            }
            return Err(error.into());
        }
    };
    ensure!(
        session.inputs().len() == 1,
        "Model must have one image input"
    );
    // A reused copy is only rechecked here, which belongs to loading it.
    if cfg!(target_os = "macos") && cache_used && !reused {
        step(backend, PrepStep::Saving);
    }
    #[cfg(target_os = "macos")]
    if let Some(entry) = &mut cache
        && let Err(error) = entry.complete(cancelled)
    {
        if !entry.reused || !cancelled() {
            entry.invalidate();
        }
        cache_detail = format!(" · Prepared-model cache not retained: {error}");
    }
    ensure!(!cancelled(), "Model preparation cancelled");
    Ok(NativeSession {
        inner: session,
        #[cfg(target_os = "macos")]
        cache,
        cache_detail,
    })
}
/// Whether `backend` starts here: its provider is in the runtime, and a
/// session on [`probe_model`] registers it and runs once, which loads the
/// same driver and libraries a real model's convolutions need.
pub(super) fn probe(environment: &Environment, backend: Backend) -> crate::core::processing::Probe {
    use crate::core::processing::Probe;
    match try_probe(environment, backend) {
        Ok(true) => Probe::Works,
        Ok(false) => Probe::NotInRuntime,
        Err(error) => Probe::Fails(error.to_string()),
    }
}
fn try_probe(environment: &Environment, backend: Backend) -> Result<bool> {
    let mut builder = Session::builder(environment)?
        .with_intra_threads(1)
        .map_err(|e| anyhow::anyhow!(e.to_string()))?
        .with_parallel_execution(false)
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let provider = match backend {
        #[cfg(target_os = "macos")]
        Backend::CoreMl => {
            let provider = ep::CoreML::default()
                .with_model_format(ep::coreml::ModelFormat::MLProgram)
                .with_compute_units(ep::coreml::ComputeUnits::All);
            if !ep::CoreML::is_available()? {
                return Ok(false);
            }
            provider.build().error_on_failure()
        }
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        Backend::Cuda => {
            let provider = cuda();
            if !ep::CUDA::is_available()? {
                return Ok(false);
            }
            provider.build().error_on_failure()
        }
        #[cfg(target_os = "windows")]
        Backend::DirectMl => {
            let provider = ep::DirectML::default();
            if !ep::DirectML::is_available()? {
                return Ok(false);
            }
            provider.build().error_on_failure()
        }
        _ => anyhow::bail!("{} is not supported on this platform", backend.label()),
    };
    // DirectML requires sequential execution and disabled memory patterns.
    if backend == Backend::DirectMl {
        builder = builder
            .with_memory_pattern(false)
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    }
    let mut session = builder
        .with_execution_providers([provider])
        .map_err(|e| anyhow::anyhow!(e.to_string()))?
        .commit_from_memory(&probe_model())?;
    let input = Tensor::from_array(([1, 1, 1, 1], vec![1.0f32].into_boxed_slice()))?;
    session.run(ort::inputs![input])?;
    Ok(true)
}
/// A one-convolution ONNX model, Y = Conv(X, W) on 1×1×1×1 float tensors
/// with W = 1, encoded here so the probe needs no model file. Convolution is
/// what every PhotoSort model relies on, and on CUDA it needs cuDNN.
/// Field numbers are those of onnx.proto.
fn probe_model() -> Vec<u8> {
    fn varint(out: &mut Vec<u8>, mut value: u64) {
        while value >= 0x80 {
            out.push(value as u8 | 0x80);
            value >>= 7;
        }
        out.push(value as u8);
    }
    fn int(out: &mut Vec<u8>, field: u64, value: u64) {
        varint(out, field << 3);
        varint(out, value);
    }
    fn bytes(out: &mut Vec<u8>, field: u64, value: &[u8]) {
        varint(out, field << 3 | 2);
        varint(out, value.len() as u64);
        out.extend_from_slice(value);
    }
    fn message(build: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut out = Vec::new();
        build(&mut out);
        out
    }
    const FLOAT: u64 = 1;
    // ValueInfoProto { name: 1, type: 2 } with TypeProto { tensor_type: 1 },
    // Tensor { elem_type: 1, shape: 2 }, TensorShapeProto { dim: 1 } and
    // Dimension { dim_value: 1 }.
    let value = |name: &str| {
        let shape = message(|s| {
            for _ in 0..4 {
                bytes(s, 1, &message(|d| int(d, 1, 1)));
            }
        });
        let tensor = message(|t| {
            int(t, 1, FLOAT);
            bytes(t, 2, &shape);
        });
        message(|v| {
            bytes(v, 1, name.as_bytes());
            bytes(v, 2, &message(|t| bytes(t, 1, &tensor)));
        })
    };
    // TensorProto { dims: 1, data_type: 2, name: 8, raw_data: 9 }.
    let weight = message(|t| {
        for _ in 0..4 {
            int(t, 1, 1);
        }
        int(t, 2, FLOAT);
        bytes(t, 8, b"W");
        bytes(t, 9, &1f32.to_le_bytes());
    });
    // AttributeProto { name: 1, i: 3, ints: 8, type: 20 }.
    const INT: u64 = 2;
    const INTS: u64 = 7;
    let ints = |name: &str, values: &[u64]| {
        message(|a| {
            bytes(a, 1, name.as_bytes());
            for value in values {
                int(a, 8, *value);
            }
            int(a, 20, INTS);
        })
    };
    // NodeProto { input: 1, output: 2, op_type: 4, attribute: 5 }. The
    // attributes are spelled out as every exported model does: Core ML
    // refuses a convolution that leaves its padding to the default.
    let node = message(|n| {
        bytes(n, 1, b"X");
        bytes(n, 1, b"W");
        bytes(n, 2, b"Y");
        bytes(n, 4, b"Conv");
        bytes(n, 5, &ints("dilations", &[1, 1]));
        bytes(
            n,
            5,
            &message(|a| {
                bytes(a, 1, b"group");
                int(a, 3, 1);
                int(a, 20, INT);
            }),
        );
        bytes(n, 5, &ints("kernel_shape", &[1, 1]));
        bytes(n, 5, &ints("pads", &[0, 0, 0, 0]));
        bytes(n, 5, &ints("strides", &[1, 1]));
    });
    // GraphProto { node: 1, name: 2, initializer: 5, input: 11, output: 12 }.
    let graph = message(|g| {
        bytes(g, 1, &node);
        bytes(g, 2, b"probe");
        bytes(g, 5, &weight);
        bytes(g, 11, &value("X"));
        bytes(g, 12, &value("Y"));
    });
    // ModelProto { ir_version: 1, graph: 7, opset_import: 8 } with
    // OperatorSetIdProto { version: 2 } for the default domain.
    message(|m| {
        int(m, 1, 8);
        bytes(m, 7, &graph);
        bytes(m, 8, &message(|o| int(o, 2, 13)));
    })
}
#[cfg(any(target_os = "windows", target_os = "linux"))]
fn cuda() -> ep::CUDA {
    ep::CUDA::default()
        .with_conv_algorithm_search(ep::cuda::ConvAlgorithmSearch::Heuristic)
        .with_conv_max_workspace(false)
        .with_arena_extend_strategy(ep::ArenaExtendStrategy::SameAsRequested)
        .with_tf32(false)
}
/// Attempts are per model, with one CPU fallback; cancellation never starts
/// another provider. Native compilation itself is not interruptible via ORT.
fn choose<T>(
    requested: Backend,
    cancelled: &dyn Fn() -> bool,
    mut attempt: impl FnMut(Backend) -> Result<T>,
) -> Result<(T, Backend, String)> {
    let mut failures = Vec::new();
    for backend in requested.candidates() {
        ensure!(!cancelled(), "Model initialization cancelled");
        match attempt(backend) {
            Ok(session) => {
                ensure!(!cancelled(), "Model initialization cancelled");
                return Ok((
                    session,
                    backend,
                    "Provider enabled; unsupported operations may use CPU".into(),
                ));
            }
            Err(error) => failures.push(format!("{}: {error}", backend.label())),
        }
    }
    ensure!(!cancelled(), "Model initialization cancelled");
    let session = attempt(Backend::Cpu)?;
    ensure!(!cancelled(), "Model initialization cancelled");
    let detail = if failures.is_empty() {
        "CPU execution".into()
    } else {
        format!("CPU fallback · {}", failures.join("; "))
    };
    Ok((session, Backend::Cpu, detail))
}
#[allow(clippy::too_many_arguments)]
pub(super) fn create(
    environment: &Environment,
    path: &Path,
    kind: &str,
    threads: usize,
    requested: Backend,
    cancelled: &dyn Fn() -> bool,
    cache: Option<&PathBuf>,
    step: &dyn Fn(Backend, PrepStep),
) -> Result<(NativeSession, Backend, String)> {
    let (session, backend, mut detail) = choose(requested, cancelled, |backend| {
        build(
            environment,
            path,
            kind,
            threads,
            backend,
            cache,
            cancelled,
            step,
        )
    })?;
    detail.push_str(&session.cache_detail);
    Ok((session, backend, detail))
}
pub(super) fn run(
    session: &mut Session,
    tensor: &Tensor<f32>,
    batch: usize,
) -> Result<Vec<Vec<f32>>> {
    let outputs = session.run(ort::inputs![tensor])?;
    ensure!(outputs.len() > 0, "Model returned no outputs");
    outputs
        .iter()
        .map(|(_, output)| {
            let (shape, values) = output.try_extract_tensor::<f32>()?;
            ensure!(
                batch == 1 || shape.first() == Some(&(batch as i64)),
                "Model output batch mismatch"
            );
            ensure!(
                !values.is_empty() && values.iter().all(|v| v.is_finite()),
                "Model returned invalid data"
            );
            Ok(values.to_vec())
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Runs local native runtime to check the accelerator probe model and report"]
    fn probe_model_runs_on_the_cpu_and_the_check_reports_each_accelerator() -> Result<()> {
        let found = crate::core::models::check_accelerators().map_err(anyhow::Error::msg)?;
        let environment = super::super::start_runtime()?;
        let mut session = Session::builder(&environment)?.commit_from_memory(&probe_model())?;
        let input = Tensor::from_array(([1, 1, 1, 1], vec![2.0f32].into_boxed_slice()))?;
        let outputs = session.run(ort::inputs![input])?;
        let (shape, values) = outputs["Y"].try_extract_tensor::<f32>()?;
        assert_eq!((&shape[..], values), (&[1, 1, 1, 1][..], &[2.0][..]));
        let offered: Vec<_> = Backend::ALL
            .into_iter()
            .filter(|b| b.on_this_platform() && !matches!(b, Backend::Cpu | Backend::Auto))
            .collect();
        assert_eq!(
            found.probes.iter().map(|(b, _)| *b).collect::<Vec<_>>(),
            offered
        );
        // Core ML is part of macOS: a failure here is the probe model's.
        #[cfg(target_os = "macos")]
        assert_eq!(
            found.probes,
            [(Backend::CoreMl, crate::core::processing::Probe::Works)]
        );
        eprintln!("{found:?}");
        Ok(())
    }
    #[test]
    fn a_run_records_the_backend_its_models_are_prepared_under() {
        use crate::core::{
            models::Models,
            processing::{Control, RunConfig},
        };
        let control = Control::default();
        let mut models = Models::with_processing(control.clone());
        control.report("dinov2", Backend::Cpu, "CPU execution".into());
        models.begin_run(
            RunConfig {
                threads: 1,
                backend: Backend::Cuda,
            },
            || false,
        );
        assert_eq!(control.prepared_for(), Backend::Cuda);
        // A new backend releases the models, so no stale placement remains.
        assert_eq!(control.placement(), None);
        // Starting a run that resolves an accelerator names it, not the setting.
        control.report("dinov2", Backend::Cuda, "Provider enabled".into());
        assert_eq!(
            control.placement().unwrap().label(),
            "Running on NVIDIA CUDA"
        );
    }
    #[test]
    fn accepted_run_cancellation_reaches_plain_inference_before_model_io() {
        use crate::core::{models::Models, processing::RunConfig};
        let mut models = Models::default();
        models.begin_run(
            RunConfig {
                threads: 1,
                backend: Backend::CoreMl,
            },
            || true,
        );
        let result = models.infer_all(
            "cancelled",
            Path::new("/missing/model.onnx"),
            1,
            vec![0.; 3],
        );
        assert!(result.unwrap_err().to_string().contains("cancelled"));
        assert_eq!((models.initializations, models.inferences), (0, 0));
    }
    #[test]
    fn missing_provider_falls_back_once_and_reports_the_reason() {
        let mut attempts = Vec::new();
        let (_, backend, detail) = choose(Backend::Cuda, &|| false, |backend| {
            attempts.push(backend);
            if backend == Backend::Cuda {
                anyhow::bail!("missing CUDA driver");
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(attempts, vec![Backend::Cuda, Backend::Cpu]);
        assert_eq!(backend, Backend::Cpu);
        assert!(detail.contains("missing CUDA driver"));
    }
    #[test]
    fn cancelled_provider_failure_does_not_initialize_cpu() {
        let cancelled = std::cell::Cell::new(false);
        let mut attempts = 0;
        assert!(
            choose::<()>(Backend::CoreMl, &|| cancelled.get(), |_| {
                attempts += 1;
                cancelled.set(true);
                anyhow::bail!("compile failed")
            })
            .is_err()
        );
        assert_eq!(attempts, 1);
    }
    #[test]
    fn successful_provider_and_cpu_requests_never_initialize_another_session() {
        for expected in [
            Backend::Cpu,
            Backend::CoreMl,
            Backend::Cuda,
            Backend::DirectMl,
        ] {
            let mut attempts = 0;
            let (_, selected, _) = choose(expected, &|| false, |_| {
                attempts += 1;
                Ok(())
            })
            .unwrap();
            assert_eq!(selected, expected);
            assert_eq!(attempts, 1);
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod native_tests {
    use super::*;
    use crate::core::{
        catalog::Catalog,
        models::Models,
        pipeline::Pipeline,
        processing::{Control, RunConfig},
    };
    #[cfg(target_arch = "aarch64")]
    #[test]
    #[ignore = "Runs installed CPU aesthetic model on seven read-only samples"]
    fn cpu_aesthetic_reuses_samples_and_honors_cancellation_and_fallback() -> Result<()> {
        let sample_root =
            PathBuf::from(std::env::var_os("PHOTOSORT_SAMPLE_DIR").expect("PHOTOSORT_SAMPLE_DIR"));
        let catalog = Catalog::scan(&sample_root, || false, |_| {})?;
        ensure!(catalog.media.len() == 7, "Expected seven samples");
        let cache = tempfile::tempdir()?;
        let mut pipeline = Pipeline::new(128 * 1024 * 1024, cache.path().into());
        let assets = catalog
            .media
            .iter()
            .map(|m| pipeline.analysis(m, || false))
            .collect::<Result<Vec<_>>>()?;
        let decodes = pipeline.stats.decodes;
        let control = Control::default();
        let mut models = Models::with_processing(control.clone());
        let config = RunConfig {
            threads: 4,
            backend: Backend::Cpu,
        };
        models.begin_run(config, || false);
        let reference = assets
            .iter()
            .map(|a| models.aesthetic(a))
            .collect::<Result<Vec<_>>>()?;
        ensure!(
            reference
                .iter()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v)),
            "Invalid score"
        );
        assert_eq!((models.initializations, models.inferences), (1, 7));

        models.begin_run(config, || true);
        assert!(
            models
                .aesthetic(&assets[0])
                .unwrap_err()
                .to_string()
                .contains("cancelled")
        );
        assert_eq!((models.initializations, models.inferences), (1, 7));
        models.begin_run(config, || false);
        assert_eq!(
            reference,
            assets
                .iter()
                .map(|a| models.aesthetic(a))
                .collect::<Result<Vec<_>>>()?
        );
        assert_eq!((models.initializations, models.inferences), (1, 14));

        models.begin_run(
            RunConfig {
                backend: Backend::Cuda,
                ..config
            },
            || false,
        );
        assert_eq!(
            reference,
            assets
                .iter()
                .map(|a| models.aesthetic(a))
                .collect::<Result<Vec<_>>>()?
        );
        assert_eq!((models.initializations, models.inferences), (2, 21));
        let status = control.status();
        assert_eq!(status.len(), 1);
        assert_eq!(status[0].backend, Backend::Cpu);
        assert!(status[0].detail.contains("not supported on this platform"));
        assert_eq!(pipeline.stats.decodes, decodes);
        println!(
            "{}",
            serde_json::json!({"samples":7,"scores":reference,
            "decodes":decodes,"initializations":models.initializations,
            "inferences":models.inferences,"cancelled_run_inferences":0,
            "repeat_and_fallback_scores_exact":true})
        );
        Ok(())
    }
    #[test]
    #[ignore = "Runs installed Core ML with disposable persistent cache and seven read-only samples"]
    fn prepared_coreml_cache_reuses_samples_and_releases_sessions_for_maintenance() -> Result<()> {
        use crate::core::cache;
        let sample_root =
            PathBuf::from(std::env::var_os("PHOTOSORT_SAMPLE_DIR").expect("PHOTOSORT_SAMPLE_DIR"));
        let catalog = Catalog::scan(&sample_root, || false, |_| {})?;
        ensure!(catalog.media.len() == 7, "Expected seven samples");
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let model_cache = root.join("prepared");
        let mut pipeline = Pipeline::new(128 * 1024 * 1024, root.join("photos"));
        let assets = catalog
            .media
            .iter()
            .map(|m| pipeline.analysis(m, || false))
            .collect::<Result<Vec<_>>>()?;
        let decodes = pipeline.stats.decodes;
        let control = Control::default();
        let config = RunConfig {
            threads: control.snapshot(),
            backend: Backend::CoreMl,
        };
        let mut models = Models::with_processing(control.clone());
        models.configure(config);
        models.configure_compiled_cache(model_cache.clone(), false);
        let start = std::time::Instant::now();
        let first = assets
            .iter()
            .map(|a| models.embedding(a))
            .collect::<Result<Vec<_>>>()?;
        let fresh_seven_ms = start.elapsed().as_secs_f64() * 1000.;
        assert_eq!(models.initializations, 1);
        assert!(control.status().iter().any(|s| s.backend == Backend::CoreMl && s.detail.contains("Prepared model cached")), "{:?}", control.status());
        let held = cache::maintain(&model_cache, Some(0), || false)?;
        assert!(held.disk_bytes > 0 && held.disk_bytes == held.pinned_disk_bytes);
        // A cache request that does not clear (a new disk limit) keeps the session.
        models.configure_compiled_cache(model_cache.clone(), false);
        assert_eq!(models.embedding(&assets[0])?, first[0]);
        assert_eq!(
            models.initializations, 1,
            "Changing the disk limit reinitialized shared model"
        );
        drop(models);
        let released = cache::maintain(&model_cache, None, || false)?;
        assert_eq!(released.pinned_disk_bytes, 0);
        assert!(released.disk_bytes > 0);

        let mut models = Models::with_processing(control.clone());
        models.configure(config);
        models.configure_compiled_cache(model_cache.clone(), false);
        let start = std::time::Instant::now();
        let reused = assets
            .iter()
            .map(|a| models.embedding(a))
            .collect::<Result<Vec<_>>>()?;
        let reused_seven_ms = start.elapsed().as_secs_f64() * 1000.;
        assert_eq!(first, reused);
        assert!(control.status().iter().any(|s| s.backend == Backend::CoreMl && s.detail.contains("Prepared model reused")), "{:?}", control.status());
        assert_eq!(models.initializations, 1);
        models.configure_compiled_cache(model_cache.clone(), true);
        assert!(
            models.sessions.is_empty(),
            "Clearing caches left native readers open"
        );
        assert!(control.status().is_empty());
        assert_eq!(
            cache::maintain(&model_cache, Some(0), || false)?.disk_bytes,
            0
        );

        // Cache maintenance must not destroy a CPU session or initialize a model.
        models.configure(RunConfig {
            backend: Backend::Cpu,
            ..config
        });
        let cpu = models.embedding(&assets[0])?;
        let initialized = models.initializations;
        models.configure_compiled_cache(model_cache.clone(), true);
        assert_eq!(models.embedding(&assets[0])?, cpu);
        assert_eq!(models.initializations, initialized);
        assert_eq!(control.status()[0].backend, Backend::Cpu);
        assert_eq!(cache::maintain(&model_cache, None, || false)?.disk_bytes, 0);
        assert_eq!(pipeline.stats.decodes, decodes);
        println!(
            "{}",
            serde_json::json!({"samples":7,"fresh_seven_ms":fresh_seven_ms,"reused_seven_ms":reused_seven_ms,"cache_bytes":released.disk_bytes,"exact_outputs":first == reused,"decodes":decodes,"clear_releases_sessions":true,"cpu_session_preserved":true})
        );
        Ok(())
    }
    #[test]
    #[ignore = "Prepares installed models with Core ML twice, as two launches would"]
    fn prepared_models_survive_relaunch() -> Result<()> {
        let _ = tracing_subscriber::fmt().with_test_writer().try_init();
        let environment = super::super::start_runtime()?;
        // PHOTOSORT_PREP_CACHE keeps the cache between two runs of this test,
        // so the second run is a real relaunch in a new process.
        let temp = tempfile::tempdir()?;
        let root = std::env::var_os("PHOTOSORT_PREP_CACHE").map_or_else(
            || temp.path().canonicalize().map(|p| p.join("cache")),
            |p| Ok(PathBuf::from(p)),
        )?;
        let kinds = std::env::var("PHOTOSORT_PREP_MODELS").unwrap_or("aesthetic".into());
        let mut timings = serde_json::Map::new();
        let launches = std::env::var_os("PHOTOSORT_PREP_CACHE").map_or(2, |_| 1);
        for launch in ["first", "second"].into_iter().take(launches) {
            let control = Control::default();
            for kind in kinds.split(',') {
                let name = crate::core::model_assets::ALL
                    .iter()
                    .find(|a| a.name.trim_end_matches(".onnx") == kind || a.name.starts_with(kind))
                    .map(|a| a.name)
                    .unwrap();
                let path = std::env::var_os("PHOTOSORT_MODEL_DIR").map_or_else(
                    || crate::core::models::model_path(name).unwrap(),
                    |dir| PathBuf::from(dir).join(name),
                );
                let kind: &'static str = Box::leak(kind.to_owned().into_boxed_str());
                let started = std::time::Instant::now();
                control.preparing(kind, Backend::CoreMl);
                let (session, backend, detail) = create(
                    &environment,
                    &path,
                    kind,
                    4,
                    Backend::CoreMl,
                    &|| false,
                    Some(&root),
                    &|backend, step| control.step(kind, backend, step),
                )?;
                control.report(kind, backend, detail.clone());
                let mut session = session;
                let output = (kind == "aesthetic")
                    .then(|| {
                        let input: Vec<f32> = (0..3 * 384 * 384)
                            .map(|i| ((i * 31) % 256) as f32 / 128. - 1.)
                            .collect();
                        let tensor =
                            Tensor::from_array(([1, 3, 384, 384], input.into_boxed_slice()))?;
                        run(&mut session, &tensor, 1)
                    })
                    .transpose()?;
                timings.insert(
                    format!("{launch}:{kind}"),
                    serde_json::json!({"millis": started.elapsed().as_millis() as u64, "detail": detail, "output": output}),
                );
                drop(session);
            }
        }
        println!("{}", serde_json::Value::Object(timings));
        Ok(())
    }
    #[test]
    #[ignore = "Runs installed Core ML DINO on all seven original samples, read only"]
    fn seven_samples_coreml_matches_cpu_and_reuses_one_session() -> Result<()> {
        let root = std::path::PathBuf::from(
            std::env::var_os("PHOTOSORT_SAMPLE_DIR").expect("PHOTOSORT_SAMPLE_DIR"),
        );
        let catalog = Catalog::scan(&root, || false, |_| {})?;
        ensure!(catalog.media.len() == 7, "Expected seven samples");
        let cache = tempfile::tempdir()?;
        let mut pipeline = Pipeline::new(128 * 1024 * 1024, cache.path().into());
        let assets = catalog
            .media
            .iter()
            .map(|m| pipeline.analysis(m, || false))
            .collect::<Result<Vec<_>>>()?;
        let decodes = pipeline.stats.decodes;
        let control = Control::default();
        let mut models = Models::with_processing(control.clone());
        let config = RunConfig {
            threads: control.snapshot(),
            backend: Backend::Cpu,
        };
        models.configure(config);
        let reference = assets
            .iter()
            .map(|a| models.embedding(a))
            .collect::<Result<Vec<_>>>()?;
        let regional = models.similarity_regions(&assets[0], &reference[0], || false)?;
        let initializations = models.initializations;
        models.configure(RunConfig {
            backend: Backend::CoreMl,
            ..config
        });
        let started = std::time::Instant::now();
        let actual = assets
            .iter()
            .map(|a| models.embedding(a))
            .collect::<Result<Vec<_>>>()?;
        let cold_ms = started.elapsed().as_secs_f64() * 1000.;
        let mut max_error = 0f32;
        for (a, b) in actual.iter().flatten().zip(reference.iter().flatten()) {
            max_error = max_error.max((a - b).abs());
        }
        ensure!(
            max_error < 0.0001,
            "Normalized descriptor error {max_error}"
        );
        let regions = models.similarity_regions(&assets[0], &actual[0], || false)?;
        ensure!(
            regions.vectors.len() == regional.vectors.len(),
            "Crop count changed"
        );
        for (a, b) in regions
            .vectors
            .iter()
            .flatten()
            .zip(regional.vectors.iter().flatten())
        {
            ensure!((a - b).abs() < 0.0001, "Regional descriptor drift");
        }
        ensure!(
            models.initializations == initializations + 1,
            "More than one shared Core ML session initialized"
        );
        ensure!(
            control
                .status()
                .iter()
                .any(|s| s.backend == Backend::CoreMl),
            "Core ML silently fell back"
        );
        let before = models.inferences;
        assert!(
            models
                .similarity_regions(&assets[0], &actual[0], || true)
                .is_err()
        );
        assert_eq!(models.inferences, before);
        assert_eq!(pipeline.stats.decodes, decodes);
        let mut warm_ms = Vec::new();
        for a in &assets {
            let start = std::time::Instant::now();
            models.embedding(a)?;
            warm_ms.push(start.elapsed().as_secs_f64() * 1000.);
        }
        // Force a provider execution error through the fixed input shape. The
        // CPU export accepts 112x112 and must reuse the already-prepared tensor.
        let path = crate::core::models::model_path("dinov2-small.onnx").unwrap();
        let small = vec![0f32; 3 * 112 * 112];
        let fallback = models.infer_all("dinov2", &path, 112, small.clone())?;
        let after_fallback = models.initializations;
        assert_eq!(after_fallback, initializations + 2);
        assert_eq!(models.infer_all("dinov2", &path, 112, small)?, fallback);
        assert_eq!(models.initializations, after_fallback);
        assert_eq!(control.status()[0].backend, Backend::Cpu);
        assert!(control.status()[0].detail.contains("inference error"));
        println!(
            "{}",
            serde_json::json!({"samples":assets.len(),"maximum_normalized_error":max_error,"cold_seven_ms":cold_ms,"warm_image_ms":warm_ms,"decodes":decodes,"initializations":models.initializations})
        );
        Ok(())
    }
    #[test]
    #[ignore = "Runs local native runtime to verify unavailable CUDA fallback stays on one CPU session"]
    fn unavailable_cuda_reuses_cpu_session_without_redecoding() -> Result<()> {
        let control = Control::default();
        let mut models = Models::with_processing(control.clone());
        models.configure(RunConfig {
            threads: 1,
            backend: Backend::Cuda,
        });
        let pixels = std::sync::Arc::new(image::RgbaImage::new(224, 224));
        let asset = crate::core::pipeline::Asset {
            decoder_warning: None,
            thumbnail: pixels.clone(),
            pixels,
            metadata: Default::default(),
        };
        let a = models.embedding(&asset)?;
        let b = models.embedding(&asset)?;
        assert_eq!(a, b);
        assert_eq!(models.initializations, 1);
        assert_eq!(models.inferences, 2);
        let status = control.status();
        assert_eq!(status[0].backend, Backend::Cpu);
        assert!(status[0].detail.contains("not supported on this platform"));
        Ok(())
    }
}

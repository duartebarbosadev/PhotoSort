// Metadata bridge; writes are allowed only on Rust-owned staging copies. Rust owns the cache and all workflow decisions.
#include <exiv2/exiv2.hpp>
#include <algorithm>
#include <cstdint>
#include <mutex>
#include <shared_mutex>
#include <string>
#include <unordered_set>

struct PhotoSortMetadata {
    size_t fields;
    uint32_t width;
    uint32_t height;
    uint32_t writable;
};
namespace {
// Thread safety, checked against Exiv2 0.28 (README "Thread Safety", src/xmp.cpp,
// src/types.cpp, properties.cpp and the bundled XMP SDK):
// - Exif, IPTC and TIFF/makernote parsing only touch the Image being read and
//   constant tables, so separate Image objects can be read on separate threads.
// - Every XMP SDK call takes the SDK's own process-wide mutex (sXMPCoreLock), and
//   the XMP namespace registry, which decode() may extend with a packet's unknown
//   namespaces, takes XmpProperties::mutex_.
// - What is left unsynchronized is first-use setup: XmpParser::initialize() writes
//   plain statics, and with EXV_ENABLE_NLS (Homebrew builds) the first translated
//   string binds the text domain behind an unguarded static flag. Both run once
//   in initialize_metadata(), before any read or write uses the library.
// - Nothing here calls XmpParser::terminate() or unregisters a namespace.
// Reads therefore share this lock and run in parallel. A write still holds it
// exclusively, so it never overlaps a read or another write, as before.
std::shared_mutex metadata_lock;
// XmpParser::registerNs() calls this around namespace registration, as the
// initialize() documentation asks for multithreaded use. It is a separate mutex:
// a write registers namespaces while it holds metadata_lock exclusively.
std::mutex xmp_namespace_mutex;
void lock_xmp_namespaces(void *, bool lock) {
    if (lock) xmp_namespace_mutex.lock();
    else xmp_namespace_mutex.unlock();
}
bool initialize_metadata() {
    // A function-local static runs once, and every caller that passes it sees its
    // effects, so later unlocked reads of Exiv2's initialized flag are ordered after
    // this write. Every entry point below calls this before touching Exiv2.
    static const bool initialized = [] {
        Exiv2::exvGettext("");
        return Exiv2::XmpParser::initialize(lock_xmp_namespaces, nullptr);
    }();
    return initialized;
}
}
using Emit = void (*)(void *, const char *, size_t, const char *, size_t, const char *, size_t);

extern "C" int photosort_metadata_read(const char *path, size_t length, void *context,
                                       Emit emit, PhotoSortMetadata *summary) noexcept {
    try {
        if (!initialize_metadata()) return 0;
        // Shared: reads run in parallel and only wait for a write (see metadata_lock).
        std::shared_lock<std::shared_mutex> lock(metadata_lock);
        // Explicitly use local file IO: metadata paths must never select a URL backend.
        auto image = Exiv2::ImageFactory::open(std::make_unique<Exiv2::FileIo>(std::string(path, length)));
        if (!image) return 0;
        image->readMetadata();
        std::unordered_set<std::string> populated;
        const auto read = [&](const auto &data) {
            for (const auto &item : data) {
                const auto key = item.key();
                const auto raw = item.toString();
                const auto type = item.typeId();
                // Python represents XMP arrays/language alternatives as list/dict
                // values, including empty collections. Scalar empty/"None" is absent.
                const bool collection = type >= Exiv2::xmpAlt && type <= Exiv2::langAlt;
                if (collection || (!raw.empty() && raw != "None")) populated.insert(key);
                else populated.erase(key);
                static const char *selected[] = {
                    "Exif.Image.Model", "Exif.Photo.LensModel", "Exif.Photo.DateTimeOriginal",
                    "Exif.Image.DateTime", "Exif.Photo.ExposureTime", "Exif.Photo.FNumber",
                    "Exif.Photo.ISOSpeedRatings", "Exif.Image.Orientation", "Exif.Photo.PixelXDimension",
                    "Exif.Photo.PixelYDimension", "Exif.GPSInfo.GPSLatitude", "Exif.GPSInfo.GPSLatitudeRef",
                    "Exif.GPSInfo.GPSLongitude", "Exif.GPSInfo.GPSLongitudeRef",
                    "Exif.Image.Rating", "Xmp.xmp.Rating", "Xmp.xmp.CreateDate", "Xmp.photoshop.DateCreated",
                    // Details panel values, formatted on the Rust side from raw codes.
                    "Exif.Image.Make", "Exif.Image.Software", "Exif.Photo.FocalLength",
                    "Exif.Photo.ExposureBiasValue", "Exif.Photo.Flash", "Exif.Photo.WhiteBalance",
                    "Exif.Photo.MeteringMode", "Exif.Photo.ExposureMode",
                    "Exif.Photo.SceneCaptureType", "Exif.Photo.ColorSpace", "Exif.Image.BitsPerSample",
                    "Exif.Photo.LensSpecification", "Xmp.aux.Lens",
                    // Tells apart shots taken within the same second.
                    "Exif.Photo.SubSecTimeOriginal"
                };
                if (std::find(std::begin(selected), std::end(selected), key) != std::end(selected)) {
                    const auto display = item.print(&image->exifData());
                    emit(context, key.data(), key.size(), raw.data(), raw.size(), display.data(), display.size());
                }
            }
        };
        read(image->exifData());
        read(image->iptcData());
        read(image->xmpData());
        // The reference's cached dictionary also contains path, dimensions, MIME
        // and file size. Numeric zero still counts as a populated value there.
        *summary = {populated.size() + 4 + !image->mimeType().empty(),
                    image->pixelWidth(),
                    image->pixelHeight(),
                    static_cast<uint32_t>((image->checkMode(Exiv2::mdExif) & Exiv2::amWrite) &&
                                          (image->checkMode(Exiv2::mdXmp) & Exiv2::amWrite))};
        return 1;
    } catch (...) {
        // A malformed or unsupported file has no embedded metadata. No C++
        // exception may cross the C boundary and no partial snapshot is published.
        return 0;
    }
}

// Never called on the source: Rust prepares a private copy, checks fingerprints,
// syncs the result and atomically commits it only after this verification succeeds.
extern "C" int photosort_metadata_write_copy(const char *path, size_t length,
                                              int rating, int orientation) noexcept {
    try {
        if (!initialize_metadata()) return 0;
        // Exclusive: a write never overlaps a read or another write.
        std::unique_lock<std::shared_mutex> lock(metadata_lock);
        if (rating < -1 || rating > 5 ||
            orientation < -1 || orientation == 0 || orientation > 8) return 0;
        auto image = Exiv2::ImageFactory::open(std::make_unique<Exiv2::FileIo>(std::string(path, length)));
        if (!image || !(image->checkMode(Exiv2::mdExif) & Exiv2::amWrite) ||
                      !(image->checkMode(Exiv2::mdXmp) & Exiv2::amWrite)) return 0;
        image->readMetadata();
        if (rating >= 0) {
            image->exifData()["Exif.Image.Rating"] = static_cast<uint16_t>(rating);
            image->xmpData()["Xmp.xmp.Rating"] = std::to_string(rating);
        }
        if (orientation >= 1) {
            image->exifData()["Exif.Image.Orientation"] = static_cast<uint16_t>(orientation);
            image->xmpData()["Xmp.tiff.Orientation"] = std::to_string(orientation);
        }
        image->writeMetadata();
        image->readMetadata();
        const auto verified = [&](const char *exif_key, const char *xmp_key, int wanted) {
            const auto exif = image->exifData().findKey(Exiv2::ExifKey(exif_key));
            const auto xmp = image->xmpData().findKey(Exiv2::XmpKey(xmp_key));
            return exif != image->exifData().end() && xmp != image->xmpData().end() &&
                   exif->toInt64() == wanted && xmp->toInt64() == wanted;
        };
        return (rating < 0 || verified("Exif.Image.Rating", "Xmp.xmp.Rating", rating)) &&
               (orientation < 0 || verified("Exif.Image.Orientation", "Xmp.tiff.Orientation", orientation));
    } catch (...) { return 0; }
}

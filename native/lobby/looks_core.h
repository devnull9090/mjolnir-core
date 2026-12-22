/* Pictures of a look, for the Armory (docs/armory.md).
 *
 * The game exports a rendered look as a PNG into one folder,
 * <ue4ss>\MJOLNIRMaps\_looks\. look_render turns that PNG into the two JPEGs
 * the hub takes, and look_read loads one of them for mjolnir_hub_upload. Both
 * run on a worker thread. A file is named by a plain name in that folder,
 * never a path, so no caller can have another file of the PC read or sent.
 *
 * Nothing here uses Lua, the network or the game. */
#pragma once
#define COBJMACROS
#include <windows.h>
#include <objbase.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wincodec.h>
#pragma comment(lib, "ole32.lib")
#pragma comment(lib, "oleaut32.lib")
#pragma comment(lib, "windowscodecs.lib")

#define LOOK_NAME_CAP 64                       /* with its NUL */
#define LOOK_UPLOAD_CAP (4u * 1024u * 1024u)   /* the hub's cap for the picture */
#define LOOK_THUMB_CAP (200u * 1024u)          /* ours: the hub takes 512 KiB, a list loads many */
#define LOOK_SOURCE_CAP (64u * 1024u * 1024u)  /* an exported PNG */
/* The hub takes 1280x720 to 2560x1440. A larger export, up to 4K, is scaled
   down, which smooths its edges. */
#define LOOK_MIN_W 1280u
#define LOOK_MAX_W 2560u
#define LOOK_SOURCE_MAX_W 3840u
#define LOOK_THUMB_W 640u
#define LOOK_THUMB_H 360u

enum look_kind { LOOK_NONE = 0, LOOK_PNG = 1, LOOK_JPEG = 2 };

/* Whether `id` can name a reply: 1 to 39 letters and digits. */
static int look_id_ok(const char *id) {
    size_t n = 0;
    for (; id[n]; n++)
        if (!((id[n] >= '0' && id[n] <= '9') || (id[n] >= 'a' && id[n] <= 'z') || (id[n] >= 'A' && id[n] <= 'Z')))
            return 0;
    return n > 0 && n < 40;
}

/* What a plain picture name says it holds; LOOK_NONE for anything else: a
   separator, a drive or stream colon, "..", a leading dot, another
   extension. */
static enum look_kind look_name_kind(const char *name) {
    size_t n = strlen(name);
    if (n < 5 || n >= LOOK_NAME_CAP || name[0] == '.' || strstr(name, "..")) return LOOK_NONE;
    for (const char *c = name; *c; c++)
        if (!((*c >= '0' && *c <= '9') || (*c >= 'a' && *c <= 'z') || (*c >= 'A' && *c <= 'Z') || *c == '_' ||
              *c == '-' || *c == '.'))
            return LOOK_NONE;
    const char *dot = strrchr(name, '.');
    if (!dot) return LOOK_NONE;
    if (_stricmp(dot, ".png") == 0) return LOOK_PNG;
    if (_stricmp(dot, ".jpg") == 0 || _stricmp(dot, ".jpeg") == 0) return LOOK_JPEG;
    return LOOK_NONE;
}

/* What the bytes are, by their signature. */
static enum look_kind look_signature(const unsigned char *b, size_t n) {
    static const unsigned char png[8] = {0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n'};
    if (n > sizeof png && memcmp(b, png, sizeof png) == 0) return LOOK_PNG;
    if (n > 3 && b[0] == 0xff && b[1] == 0xd8 && b[2] == 0xff) return LOOK_JPEG;
    return LOOK_NONE;
}

/* Where a PNG ends: past its last chunk, or 0 when it has none. Windows
   decodes one cut short without a word and leaves the rest of it black. The
   game pads its exports with zeros, which the hub refuses. */
static DWORD look_png_end(const unsigned char *b, DWORD n) {
    DWORD at = 8;
    while (n >= 12 && at <= n - 12) {
        DWORD size = (DWORD)b[at] << 24 | (DWORD)b[at + 1] << 16 | (DWORD)b[at + 2] << 8 | b[at + 3];
        if (size > n - 12 - at) return 0;
        int last = memcmp(b + at + 4, "IEND", 4) == 0;
        at += 12 + size;
        if (last) return at;
    }
    return 0;
}

/* Whether an upload may go to `path` (below the hub API): one leading slash
   and only the characters of a route and its plain query, so neither a host,
   a parent folder nor an escape fits in it. */
static int look_route_ok(const char *path) {
    if (path[0] != '/' || !path[1] || strstr(path, "//") || strstr(path, "..")) return 0;
    for (const char *c = path; *c; c++)
        if (!((*c >= '0' && *c <= '9') || (*c >= 'a' && *c <= 'z') || (*c >= 'A' && *c <= 'Z') ||
              strchr("/_-.?=&", *c)))
            return 0;
    return 1;
}

/* The picture `name` in `folder` (with its trailing backslash), whole, or
   NULL and why. Its signature must be the one its extension promises, and a
   PNG is given without what follows its last chunk. A link is refused: it
   would name a file elsewhere. */
static unsigned char *look_read(const char *folder, const char *name, DWORD cap, DWORD *length, const char **why) {
    *length = 0;
    enum look_kind kind = look_name_kind(name);
    if (kind == LOOK_NONE) {
        *why = "a picture must be a plain .png or .jpg name";
        return NULL;
    }
    char path[MAX_PATH];
    int n = snprintf(path, sizeof path, "%s%s", folder, name);
    if (n < 0 || n >= (int)sizeof path) {
        *why = "the picture's path is too long";
        return NULL;
    }
    HANDLE f = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT, NULL);
    if (f == INVALID_HANDLE_VALUE) {
        *why = "no such picture";
        return NULL;
    }
    unsigned char *bytes = NULL;
    BY_HANDLE_FILE_INFORMATION info;
    if (GetFileType(f) != FILE_TYPE_DISK || !GetFileInformationByHandle(f, &info) ||
        (info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY))) {
        *why = "the picture is not a plain file";
    } else if (info.nFileSizeHigh || info.nFileSizeLow > cap) {
        *why = "the picture is too large";
    } else if (!info.nFileSizeLow || (bytes = (unsigned char *)malloc(info.nFileSizeLow)) == NULL) {
        *why = "the picture could not be read";
    } else {
        DWORD got = 0;
        if (!ReadFile(f, bytes, info.nFileSizeLow, &got, NULL) || got != info.nFileSizeLow)
            *why = "the picture could not be read";
        else if (look_signature(bytes, got) != kind)
            *why = "the file is not the picture its name says";
        else if ((*length = kind == LOOK_PNG ? look_png_end(bytes, got) : got) == 0)
            *why = "the picture was cut short";
        if (!*length) {
            free(bytes);
            bytes = NULL;
        }
    }
    CloseHandle(f);
    return bytes;
}

struct look_jpeg {
    unsigned char *bytes;
    DWORD length;
    UINT width, height;
    int quality;
};

/* `source` as a JPEG in memory, at quality 90, or lower when that is over
   `cap`. 1 when out holds it. */
static int look_encode(IWICImagingFactory *factory, IWICBitmapSource *source, DWORD cap, struct look_jpeg *out) {
    static const int qualities[] = {90, 80, 70, 60};
    if (FAILED(IWICBitmapSource_GetSize(source, &out->width, &out->height))) return 0;
    for (size_t i = 0; i < sizeof qualities / sizeof qualities[0] && !out->bytes; i++) {
        IStream *stream = NULL;
        IWICBitmapEncoder *encoder = NULL;
        IWICBitmapFrameEncode *frame = NULL;
        IPropertyBag2 *options = NULL;
        WICPixelFormatGUID format = GUID_WICPixelFormat24bppBGR;
        PROPBAG2 option;
        VARIANT value;
        memset(&option, 0, sizeof option);
        option.pstrName = L"ImageQuality";
        VariantInit(&value);
        value.vt = VT_R4;
        value.fltVal = (float)qualities[i] / 100.0f;
        ULARGE_INTEGER end;
        LARGE_INTEGER zero;
        end.QuadPart = 0;
        zero.QuadPart = 0;
        HRESULT hr = CreateStreamOnHGlobal(NULL, TRUE, &stream);
        if (SUCCEEDED(hr)) hr = IWICImagingFactory_CreateEncoder(factory, &GUID_ContainerFormatJpeg, NULL, &encoder);
        if (SUCCEEDED(hr)) hr = IWICBitmapEncoder_Initialize(encoder, stream, WICBitmapEncoderNoCache);
        if (SUCCEEDED(hr)) hr = IWICBitmapEncoder_CreateNewFrame(encoder, &frame, &options);
        if (SUCCEEDED(hr)) hr = IPropertyBag2_Write(options, 1, &option, &value);
        if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_Initialize(frame, options);
        if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_SetSize(frame, out->width, out->height);
        if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_SetPixelFormat(frame, &format);
        if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_WriteSource(frame, source, NULL);
        if (SUCCEEDED(hr)) hr = IWICBitmapFrameEncode_Commit(frame);
        if (SUCCEEDED(hr)) hr = IWICBitmapEncoder_Commit(encoder);
        if (SUCCEEDED(hr)) hr = IStream_Seek(stream, zero, STREAM_SEEK_END, &end);
        if (SUCCEEDED(hr) && end.QuadPart > 0 && end.QuadPart <= cap) {
            ULONG got = 0;
            unsigned char *bytes = (unsigned char *)malloc((size_t)end.QuadPart);
            if (bytes && SUCCEEDED(IStream_Seek(stream, zero, STREAM_SEEK_SET, NULL)) &&
                SUCCEEDED(IStream_Read(stream, bytes, (ULONG)end.QuadPart, &got)) && got == end.QuadPart) {
                out->bytes = bytes;
                out->length = got;
                out->quality = qualities[i];
            } else {
                free(bytes);
                hr = E_FAIL;
            }
        }
        if (options) IPropertyBag2_Release(options);
        if (frame) IWICBitmapFrameEncode_Release(frame);
        if (encoder) IWICBitmapEncoder_Release(encoder);
        if (stream) IStream_Release(stream);
        if (FAILED(hr)) return 0;
    }
    return out->bytes != NULL;
}

/* look_encode of `source` at another size. */
static int look_encode_at(IWICImagingFactory *factory, IWICBitmapSource *source, UINT width, UINT height, DWORD cap,
                          struct look_jpeg *out) {
    IWICBitmapScaler *scaler = NULL;
    int ok = SUCCEEDED(IWICImagingFactory_CreateBitmapScaler(factory, &scaler)) &&
             SUCCEEDED(IWICBitmapScaler_Initialize(scaler, source, width, height, WICBitmapInterpolationModeFant)) &&
             look_encode(factory, (IWICBitmapSource *)scaler, cap, out);
    if (scaler) IWICBitmapScaler_Release(scaler);
    return ok;
}

/* `bytes` (a PNG) as the hub's two JPEGs. NULL, or why not; the
   caller frees both outputs either way. The export's alpha is dropped, not
   blended: a scene capture can leave any value in it. */
static const char *look_convert(unsigned char *bytes, DWORD length, struct look_jpeg *full, struct look_jpeg *thumb) {
    const char *why = NULL;
    IWICImagingFactory *factory = NULL;
    IWICStream *stream = NULL;
    IWICBitmapDecoder *decoder = NULL;
    IWICBitmapFrameDecode *frame = NULL;
    IWICFormatConverter *converter = NULL;
    IWICBitmap *bitmap = NULL;
    UINT w = 0, h = 0;
    HRESULT init = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IWICImagingFactory,
                                (void **)&factory))) {
        why = "Windows Imaging is not available";
    } else if (FAILED(IWICImagingFactory_CreateStream(factory, &stream)) ||
               FAILED(IWICStream_InitializeFromMemory(stream, bytes, length)) ||
               FAILED(IWICImagingFactory_CreateDecoderFromStream(factory, (IStream *)stream, NULL,
                                                                 WICDecodeMetadataCacheOnDemand, &decoder)) ||
               FAILED(IWICBitmapDecoder_GetFrame(decoder, 0, &frame)) ||
               FAILED(IWICBitmapFrameDecode_GetSize(frame, &w, &h))) {
        why = "the picture could not be decoded";
    } else if (w < LOOK_MIN_W || w > LOOK_SOURCE_MAX_W || (unsigned long long)w * 9 != (unsigned long long)h * 16) {
        /* Read from the header: nothing this size has been decoded yet. */
        why = "the picture must be 16:9, 1280x720 to 3840x2160";
    } else if (FAILED(IWICImagingFactory_CreateFormatConverter(factory, &converter)) ||
               FAILED(IWICFormatConverter_Initialize(converter, (IWICBitmapSource *)frame,
                                                     &GUID_WICPixelFormat24bppBGR, WICBitmapDitherTypeNone, NULL, 0.0,
                                                     WICBitmapPaletteTypeCustom)) ||
               FAILED(IWICImagingFactory_CreateBitmapFromSource(factory, (IWICBitmapSource *)converter,
                                                                WICBitmapCacheOnLoad, &bitmap))) {
        why = "the picture could not be decoded";
    } else {
        IWICBitmapSource *pixels = (IWICBitmapSource *)bitmap;
        int ok = w > LOOK_MAX_W ? look_encode_at(factory, pixels, LOOK_MAX_W, LOOK_MAX_W * 9 / 16, LOOK_UPLOAD_CAP, full)
                                : look_encode(factory, pixels, LOOK_UPLOAD_CAP, full);
        if (!ok || !look_encode_at(factory, pixels, LOOK_THUMB_W, LOOK_THUMB_H, LOOK_THUMB_CAP, thumb))
            why = "the picture could not be written as JPEG";
    }
    if (bitmap) IWICBitmap_Release(bitmap);
    if (converter) IWICFormatConverter_Release(converter);
    if (frame) IWICBitmapFrameDecode_Release(frame);
    if (decoder) IWICBitmapDecoder_Release(decoder);
    if (stream) IWICStream_Release(stream);
    if (factory) IWICImagingFactory_Release(factory);
    if (SUCCEEDED(init)) CoUninitialize();
    return why;
}

/* Writes one file whole or not at all: a .part file named by the request,
   renamed over `name`. */
static int look_write(const char *folder, const char *name, const char *id, const struct look_jpeg *jpeg) {
    char path[MAX_PATH], part[MAX_PATH];
    int n = snprintf(path, sizeof path, "%s%s", folder, name);
    int p = snprintf(part, sizeof part, "%s%s.part", folder, id);
    if (n < 0 || n >= (int)sizeof path || p < 0 || p >= (int)sizeof part) return 0;
    FILE *f = fopen(part, "wb");
    if (!f) return 0;
    int ok = fwrite(jpeg->bytes, 1, jpeg->length, f) == jpeg->length;
    ok = fclose(f) == 0 && ok;
    ok = ok && MoveFileExA(part, path, MOVEFILE_REPLACE_EXISTING);
    if (!ok) DeleteFileA(part);
    return ok;
}

/* The names of one render, checked: NULL, or what is wrong. */
static const char *look_render_check(const char *id, const char *source, const char *full, const char *thumb) {
    if (!look_id_ok(id)) return "a request id is letters and digits";
    if (look_name_kind(source) != LOOK_PNG) return "the source must be a plain .png name";
    if (look_name_kind(full) != LOOK_JPEG || look_name_kind(thumb) != LOOK_JPEG)
        return "both results must be plain .jpg names";
    if (_stricmp(full, thumb) == 0) return "the picture and its thumbnail need two names";
    return NULL;
}

/* Turns <source> into <full> and <thumb>, all in `folder`. NULL, or why not;
   the sizes are in the two results, whose bytes are freed here. */
static const char *look_render(const char *folder, const char *id, const char *source, const char *full_name,
                               const char *thumb_name, struct look_jpeg *full, struct look_jpeg *thumb) {
    memset(full, 0, sizeof *full);
    memset(thumb, 0, sizeof *thumb);
    const char *why = look_render_check(id, source, full_name, thumb_name);
    if (why) return why;
    DWORD length = 0;
    unsigned char *bytes = look_read(folder, source, LOOK_SOURCE_CAP, &length, &why);
    if (!bytes) return why;
    why = look_convert(bytes, length, full, thumb);
    free(bytes);
    if (!why && !look_write(folder, full_name, id, full)) {
        why = "the JPEG could not be saved";
    } else if (!why && !look_write(folder, thumb_name, id, thumb)) {
        /* Both or neither: a picture is no use without its thumbnail. */
        char path[MAX_PATH];
        snprintf(path, sizeof path, "%s%s", folder, full_name);
        DeleteFileA(path);
        why = "the JPEG could not be saved";
    }
    free(full->bytes);
    free(thumb->bytes);
    full->bytes = thumb->bytes = NULL;
    return why;
}

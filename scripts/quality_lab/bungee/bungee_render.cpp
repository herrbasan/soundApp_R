// Offline Bungee Basic render wrapper for the SoundApp quality lab.
// Matches stretch-render's contract: --in <wav> --out <wav> --pitch <semitone> --tempo <ratio>.
// Emits IEEE float32 stereo at the input rate, length round(inFrames / tempo).
// The Bungee library is linked as a static third-party dependency; no Bungee source lives here.

#include <bungee/Bungee.h>

#include <algorithm>
#include <cerrno>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <limits>
#include <string>
#include <vector>

namespace {

struct Options {
    std::string input;
    std::string output;
    double pitchSt = 0.0;
    double tempo = 1.0;
};

struct WavData {
    int rate = 0;
    int channels = 0;
    std::vector<float> interleaved;  // frames * channels, original channel count
    int64_t frames = 0;
};

[[noreturn]] void fail(const std::string &msg) {
    std::fprintf(stderr, "bungee-render: %s\n", msg.c_str());
    std::exit(1);
}

[[noreturn]] void usageFail(const std::string &msg) {
    std::fprintf(stderr, "bungee-render: %s\n", msg.c_str());
    std::fprintf(stderr,
                 "usage: bungee-render --in <in.wav> --out <out.wav> [--pitch <semitones>] [--tempo <ratio>]\n");
    std::exit(2);
}

uint16_t rd16(const unsigned char *p) { return uint16_t(p[0]) | (uint16_t(p[1]) << 8); }
uint32_t rd32(const unsigned char *p) {
    return uint32_t(p[0]) | (uint32_t(p[1]) << 8) | (uint32_t(p[2]) << 16) | (uint32_t(p[3]) << 24);
}
void wr16(unsigned char *p, uint16_t v) {
    p[0] = static_cast<unsigned char>(v & 0xff);
    p[1] = static_cast<unsigned char>((v >> 8) & 0xff);
}
void wr32(unsigned char *p, uint32_t v) {
    p[0] = static_cast<unsigned char>(v & 0xff);
    p[1] = static_cast<unsigned char>((v >> 8) & 0xff);
    p[2] = static_cast<unsigned char>((v >> 16) & 0xff);
    p[3] = static_cast<unsigned char>((v >> 24) & 0xff);
}

bool parseDouble(const std::string &s, double &out) {
    if (s.empty()) return false;
    char *end = nullptr;
    errno = 0;
    out = std::strtod(s.c_str(), &end);
    if (errno != 0 || end == s.c_str() || *end != '\0') return false;
    return std::isfinite(out);
}

Options parseArgs(int argc, char **argv) {
    Options o;
    bool haveIn = false, haveOut = false;
    for (int i = 1; i < argc; ++i) {
        std::string a = argv[i];
        auto next = [&](const char *flag) -> std::string {
            if (i + 1 >= argc) usageFail(std::string(flag) + " requires a value");
            return argv[++i];
        };
        if (a == "--in") {
            o.input = next("--in");
            haveIn = true;
        } else if (a == "--out") {
            o.output = next("--out");
            haveOut = true;
        } else if (a == "--pitch") {
            if (!parseDouble(next("--pitch"), o.pitchSt)) usageFail("--pitch: not a finite number");
        } else if (a == "--tempo") {
            if (!parseDouble(next("--tempo"), o.tempo)) usageFail("--tempo: not a finite number");
        } else if (a == "-h" || a == "--help") {
            std::printf(
                "bungee-render: offline Bungee Basic render (float32 stereo, exact 1/tempo length)\n"
                "usage: bungee-render --in <in.wav> --out <out.wav> [--pitch <semitones>] [--tempo <ratio>]\n");
            std::exit(0);
        } else {
            usageFail("unknown argument: " + a);
        }
    }
    if (!haveIn) usageFail("missing --in <path>");
    if (!haveOut) usageFail("missing --out <path>");
    if (o.pitchSt < -48.0 || o.pitchSt > 48.0) usageFail("--pitch outside -48..+48 semitones");
    if (!(o.tempo > 0.0) || o.tempo > 100.0) usageFail("--tempo must be in (0, 100] (forward playback)");
    return o;
}

WavData readWav(const std::string &path) {
    std::ifstream f(path, std::ios::binary);
    if (!f) fail("cannot open input: " + path);
    std::vector<unsigned char> raw((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    if (f.bad()) fail("read error on input: " + path);
    if (raw.size() < 12) fail("malformed WAV: file shorter than RIFF header");
    if (std::memcmp(raw.data(), "RIFF", 4) != 0) fail("malformed WAV: missing RIFF");
    if (std::memcmp(raw.data() + 8, "WAVE", 4) != 0) fail("malformed WAV: missing WAVE");
    const uint32_t riffSize = rd32(raw.data() + 4);
    if (uint64_t(riffSize) + 8 > raw.size()) fail("malformed WAV: RIFF size exceeds file length");

    bool haveFmt = false, haveData = false;
    uint16_t tag = 0, channels = 0, bits = 0, blockAlign = 0;
    uint32_t rate = 0, byteRate = 0;
    const unsigned char *dataPtr = nullptr;
    uint32_t dataSize = 0;

    size_t pos = 12;
    const size_t limit = std::min<size_t>(raw.size(), uint64_t(riffSize) + 8);
    while (pos + 8 <= limit) {
        const unsigned char *hdr = raw.data() + pos;
        const uint32_t size = rd32(hdr + 4);
        if (uint64_t(pos) + 8 + size > raw.size()) fail("malformed WAV: chunk exceeds file length");
        if (std::memcmp(hdr, "fmt ", 4) == 0) {
            if (haveFmt) fail("malformed WAV: duplicate fmt chunk");
            if (size < 16) fail("malformed WAV: short fmt chunk");
            tag = rd16(hdr + 8);
            channels = rd16(hdr + 10);
            rate = rd32(hdr + 12);
            byteRate = rd32(hdr + 16);
            blockAlign = rd16(hdr + 20);
            bits = rd16(hdr + 22);
            haveFmt = true;
        } else if (std::memcmp(hdr, "data", 4) == 0) {
            if (haveData) fail("malformed WAV: duplicate data chunk");
            dataPtr = hdr + 8;
            dataSize = size;
            haveData = true;
        }
        pos += 8 + size + (size & 1u);
    }
    if (!haveFmt) fail("malformed WAV: missing fmt chunk");
    if (!haveData) fail("malformed WAV: missing data chunk");
    if (channels != 1 && channels != 2) {
        fail("unsupported WAV: channel count " + std::to_string(channels) + " (need mono or stereo)");
    }
    if (rate < 8000 || rate > 384000) fail("unsupported WAV: sample rate " + std::to_string(rate));
    const bool pcm16 = (tag == 1 && bits == 16);
    const bool f32 = (tag == 3 && bits == 32);
    if (!pcm16 && !f32) {
        fail("unsupported WAV format: tag " + std::to_string(tag) + " bits " + std::to_string(bits) +
             " (need PCM16 or IEEE float32)");
    }
    const uint16_t expectedAlign = uint16_t(channels * (bits / 8));
    if (blockAlign != expectedAlign) fail("malformed WAV: inconsistent blockAlign");
    if (byteRate != uint64_t(rate) * expectedAlign) fail("malformed WAV: inconsistent byteRate");
    if (dataSize % expectedAlign != 0) fail("malformed WAV: data size is not a whole number of frames");

    WavData w;
    w.rate = int(rate);
    w.channels = channels;
    w.frames = int64_t(dataSize / expectedAlign);
    if (w.frames <= 0) fail("malformed WAV: no audio frames");
    w.interleaved.resize(size_t(w.frames) * channels);
    if (pcm16) {
        for (size_t i = 0; i < w.interleaved.size(); ++i) {
            const int16_t v = int16_t(rd16(dataPtr + 2 * i));
            w.interleaved[i] = float(v) / 32768.0f;
        }
    } else {
        for (size_t i = 0; i < w.interleaved.size(); ++i) {
            const uint32_t u = rd32(dataPtr + 4 * i);
            float x;
            std::memcpy(&x, &u, sizeof(x));
            if (!std::isfinite(x)) {
                fail("malformed WAV: non-finite float sample at interleaved index " + std::to_string(i));
            }
            w.interleaved[i] = x;
        }
    }
    return w;
}

void writeWavF32Stereo(const std::string &path, int rate, const std::vector<float> &interleaved) {
    const int64_t frames = int64_t(interleaved.size() / 2);
    const uint64_t dataBytes = uint64_t(frames) * 2 * 4;
    if (dataBytes > 0xFFFFFFFFull - 64) fail("output too large for RIFF/WAVE");
    unsigned char hdr[44];
    std::memcpy(hdr, "RIFF", 4);
    wr32(hdr + 4, uint32_t(36 + dataBytes));
    std::memcpy(hdr + 8, "WAVE", 4);
    std::memcpy(hdr + 12, "fmt ", 4);
    wr32(hdr + 16, 16);
    wr16(hdr + 20, 3);  // IEEE float
    wr16(hdr + 22, 2);  // stereo
    wr32(hdr + 24, uint32_t(rate));
    wr32(hdr + 28, uint32_t(rate) * 2 * 4);
    wr16(hdr + 32, 8);
    wr16(hdr + 34, 32);
    std::memcpy(hdr + 36, "data", 4);
    wr32(hdr + 40, uint32_t(dataBytes));

    std::ofstream f(path, std::ios::binary | std::ios::trunc);
    if (!f) fail("cannot open output: " + path);
    f.write(reinterpret_cast<const char *>(hdr), 44);
    if (!interleaved.empty()) {
        f.write(reinterpret_cast<const char *>(interleaved.data()), std::streamsize(dataBytes));
    }
    if (!f) fail("write error on output: " + path);
}

}  // namespace

int main(int argc, char **argv) {
    const Options opts = parseArgs(argc, argv);
    const WavData in = readWav(opts.input);

    using Stretcher = Bungee::Stretcher<Bungee::Basic>;
    const char *edition = Stretcher::edition();
    const char *version = Stretcher::version();
    if (!edition || std::string(edition) != "Basic") fail("unexpected Bungee edition");

    const int rate = in.rate;
    const int64_t inFrames = in.frames;
    const double pitchScale = std::pow(2.0, opts.pitchSt / 12.0);
    const double speed = opts.tempo;
    // Lab exact-length policy: round(input frames / tempo) at equal in/out rate.
    const int64_t targetFrames = int64_t(std::llround(double(inFrames) / speed));
    if (targetFrames < 1) fail("computed output length is less than one frame");

    Stretcher stretcher({rate, rate}, 2, 0);
    stretcher.enableInstrumentation(false);

    // Per-channel non-interleaved buffer with guard padding so input chunks centred outside
    // [0, inFrames) are addressable; Bungee is told about the muted edges explicitly.
    const int maxInputChunk = stretcher.maxInputFrameCount();
    const int pad = maxInputChunk + (1 << 16);
    const int64_t stride64 = int64_t(pad) + inFrames + pad;
    if (stride64 > std::numeric_limits<intptr_t>::max() / 2) fail("input too large");
    const intptr_t stride = intptr_t(stride64);
    std::vector<float> buffer(size_t(stride) * 2, 0.0f);
    for (int64_t i = 0; i < inFrames; ++i) {
        const float l = in.interleaved[size_t(i * in.channels)];
        const float r = in.channels == 2 ? in.interleaved[size_t(i * in.channels + 1)] : l;
        buffer[size_t(pad + i)] = l;
        buffer[size_t(stride + pad + i)] = r;
    }

    Bungee::Request request{};
    request.position = 0.0;
    request.speed = speed;
    request.pitch = pitchScale;
    request.reset = true;
    // Request{} zero-initialises resampleMode to resampleMode_autoOut (Modes.h).
    stretcher.preroll(request);

    std::vector<float> out;
    out.reserve(size_t(targetFrames) * 2);
    int64_t droppedLead = 0;
    int64_t droppedTail = 0;
    int64_t renderedFrames = 0;  // frames accepted into out (after lead trim, before tail trim)
    int64_t grains = 0;
    const int64_t maxGrains = 4096 + 16 * (inFrames + targetFrames) / std::max<int64_t>(1, 512);

    while (int64_t(out.size() / 2) < targetFrames) {
        if (++grains > maxGrains) {
            fail("incomplete drain: still at " + std::to_string(out.size() / 2) + " of " +
                 std::to_string(targetFrames) + " frames after " + std::to_string(grains) + " grains");
        }
        const Bungee::InputChunk ic = stretcher.specifyGrain(request);
        const int chunkFrames = ic.end - ic.begin;
        if (chunkFrames <= 0) fail("Bungee specifyGrain returned an empty input chunk");
        if (ic.begin < -pad || ic.end > inFrames + pad) {
            fail("Bungee requested input chunk outside padded buffer (" + std::to_string(ic.begin) + ".." +
                 std::to_string(ic.end) + ")");
        }
        const int muteHead = std::clamp(-ic.begin, 0, chunkFrames);
        const int muteTail = std::clamp<int>(int(ic.end - inFrames), 0, chunkFrames);
        const float *data = buffer.data() + pad + ic.begin;
        stretcher.analyseGrain(data, stride, muteHead, muteTail);

        Bungee::OutputChunk oc{};
        stretcher.synthesiseGrain(oc);
        stretcher.next(request);

        if (oc.frameCount < 0 || (oc.frameCount > 0 && !oc.data)) fail("Bungee returned an invalid output chunk");
        if (oc.frameCount == 0 || !oc.request[0] || !oc.request[1]) continue;
        const double posBegin = oc.request[0]->position;
        const double posEnd = oc.request[1]->position;
        if (std::isnan(posBegin) || std::isnan(posEnd)) continue;
        if (posBegin == posEnd) fail("Bungee output chunk has zero position span");

        int drop = 0;
        {
            // Upstream CommandLine::write convention: strip the negative-position preroll lead.
            const double nPrerollInput = posEnd > posBegin ? std::max(0.0, -posBegin) : 0.0;
            const double lead = std::round(nPrerollInput);
            const double ratio = double(oc.frameCount) / std::fabs(posEnd - posBegin);
            drop = int(std::min<int64_t>(oc.frameCount, int64_t(std::llround(lead * ratio))));
        }
        droppedLead += drop;
        const int begin = drop;
        int64_t take = oc.frameCount - begin;
        const int64_t need = targetFrames - int64_t(out.size() / 2);
        if (take > need) {
            droppedTail += take - need;
            take = need;
        }
        for (int64_t f = 0; f < take; ++f) {
            const float l = oc.data[begin + f];
            const float r = oc.data[oc.channelStride + begin + f];
            if (!std::isfinite(l) || !std::isfinite(r)) {
                fail("Bungee output contains non-finite samples at output frame " +
                     std::to_string(renderedFrames + f));
            }
            out.push_back(l);
            out.push_back(r);
        }
        renderedFrames += take;
    }

    const int64_t outFrames = int64_t(out.size() / 2);
    if (outFrames != targetFrames) {
        fail("incomplete drain: rendered " + std::to_string(outFrames) + " of " + std::to_string(targetFrames) +
             " frames");
    }
    float peak = 0.0f;
    for (float x : out) peak = std::max(peak, std::fabs(x));

    writeWavF32Stereo(opts.output, rate, out);
    std::printf("bungee-render: edition=%s version=%s in_frames=%lld out_frames=%lld target=%lld lead_trim=%lld "
                "tail_trim=%lld grains=%lld peak=%.6f pitch=%.6f tempo=%.6f\n",
                edition, version ? version : "", static_cast<long long>(inFrames), static_cast<long long>(outFrames),
                static_cast<long long>(targetFrames), static_cast<long long>(droppedLead),
                static_cast<long long>(droppedTail), static_cast<long long>(grains), double(peak), pitchScale, speed);
    return 0;
}

// C ABI shim over Bungee Basic (third-party, MPL-2.0) for the SoundApp
// stretcher thread. The upstream checkout lives outside this repository at
// .deps/bungee (pinned commit f52feafedd8e7423982daba1a9a48f7ddfd76f85,
// v2.4.43) and is compiled unmodified into the `bungee_bridge` static lib by
// build.rs. This shim is the only Bungee-facing file we author.
//
// Streaming uses `Bungee::Stream<Bungee::Basic>`: it wraps Stretcher<Basic>
// and turns the granular specify/analyse/synthesise protocol into a forward
// `process(input, output, inFrames, outFramesIdeal, pitch)` call. Output frame
// count is floor/ceil of the ideal count; positions are in input (media)
// frames at equal in/out sample rate.
//
// Reset contract: `bungee_create` always constructs a fresh Stretcher + Stream
// pair, and reset = destroy + create. A fresh Stream constructed over an
// already-used Stretcher aborts inside an unconditional upstream call-order
// check (a completed process() leaves the sequence expecting analyseGrain,
// while a new Stream's first call is specifyGrain), and because
// instrumentation is disabled that abort is silent. Reusing a Stream via
// reset is therefore not viable; recreating both is the supported reset.

#include <bungee/Bungee.h>
#include <bungee/Stream.h>

#include <cmath>
#include <limits>

namespace {

using Stretcher = Bungee::Stretcher<Bungee::Basic>;
using Stream = Bungee::Stream<Bungee::Basic>;

struct BungeeHandle {
    Stretcher *stretcher;
    Stream *stream;
};

} // namespace

extern "C" {

const char *bungee_edition(void) {
    return Stretcher::edition();
}

const char *bungee_version(void) {
    return Stretcher::version();
}

BungeeHandle *bungee_create(int sample_rate, int max_input_frames) {
    if (sample_rate <= 0 || max_input_frames <= 0) return nullptr;
    const Bungee::SampleRates rates{sample_rate, sample_rate};
    Stretcher *st = new Stretcher(rates, 2, 0);
    st->enableInstrumentation(false);
    BungeeHandle *h = new BungeeHandle{st, nullptr};
    h->stream = new Stream(*st, max_input_frames, 2);
    return h;
}

void bungee_destroy(BungeeHandle *h) {
    if (!h) return;
    delete h->stream;
    delete h->stretcher;
    delete h;
}

// Returns the number of output frames written (>= 0), or a negative code on a
// violated precondition (never expected from the Rust stage; surfaced loudly
// there). `input_frames` must be > 0. Muted input is both channel pointers
// null (Stream fills zeros); otherwise both must be non-null. `out_capacity`
// is checked against Stream's documented bound ceil(output_frames_ideal) + 1
// before the call so the engine can never overrun the caller's buffers.
int bungee_process(BungeeHandle *h, const float *in_l, const float *in_r,
                   float *out_l, float *out_r, int input_frames,
                   double output_frames_ideal, double pitch,
                   int out_capacity) {
    if (!h || !h->stream || !out_l || !out_r) return -1;
    if (input_frames <= 0) return -1;
    if ((in_l == nullptr) != (in_r == nullptr)) return -1;
    if (!(output_frames_ideal > 0.0) || !std::isfinite(output_frames_ideal)) return -1;
    if (!(pitch > 0.0) || !std::isfinite(pitch)) return -1;
    if (std::ceil(output_frames_ideal) + 1.0 > static_cast<double>(out_capacity)) return -2;

    const float *const inputs[2] = {in_l, in_r};
    const float *const *input_pointers = in_l ? inputs : nullptr;
    float *const outputs[2] = {out_l, out_r};
    const int got = h->stream->process(input_pointers, outputs, input_frames,
                                       output_frames_ideal, pitch);
    if (got < 0 || got > out_capacity) return -3;
    return got;
}

// Position (in input/media frames) of the next output frame, or NaN while no
// output frame exists yet (Stream::outputPosition contract).
double bungee_output_position(const BungeeHandle *h) {
    if (!h || !h->stream) return std::numeric_limits<double>::quiet_NaN();
    return h->stream->outputPosition();
}

// Stream::latency() = inputPosition() - outputPosition(): latency in input
// (media) frames, or NaN before the first output frame. Note that
// inputPosition() counts every frame fed, including muted EOF-drain frames,
// so the Rust stage derives media latency from its own media counter.
double bungee_latency(const BungeeHandle *h) {
    if (!h || !h->stream) return std::numeric_limits<double>::quiet_NaN();
    return h->stream->latency();
}

// Largest frame count Stream::specifyGrain can request for one grain — the
// input buffer depth the Stream owner must be sized for (diagnostics/tests).
int bungee_max_input_frame_count(const BungeeHandle *h) {
    return (h && h->stretcher) ? h->stretcher->maxInputFrameCount() : 0;
}

} // extern "C"

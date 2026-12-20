use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use soundapp_stretch::{Config, Params, StretchEngine};

struct CountingAlloc;

static ALLOCS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn t13_no_allocation_after_new() {
    let frames = 8192usize;
    let mut input = vec![0.0f32; 2 * frames];
    let mut tick = 0x1234_4321_8765_5678u64;
    for v in input.iter_mut() {
        tick = tick
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        *v = ((tick >> 40) as u32 as f32 / (1u32 << 24) as f32 - 1.0) * 0.03;
    }
    // T24: transient impulses so the TimeDomain segment path (grains + WSOLA + return anchor)
    // runs inside the measured region.
    for k in (250..frames).step_by(1500) {
        input[2 * k] += 0.9;
        input[2 * k + 1] += 0.9;
    }
    let mut out = vec![0.0f32; 2 * 1024];
    let mut td_segments_seen = 0u64;

    let mut cfg = Config::new(48_000);
    cfg.auto_bypass = false;
    let mut e = StretchEngine::new(cfg);
    let p_a = Params {
        pitch_semitones: 5.0,
        tempo_ratio: 1.25,
    };
    let p_b = Params {
        pitch_semitones: -3.0,
        tempo_ratio: 0.8,
    };
    e.set_params(p_a);

    let base = ALLOCS.load(Ordering::Relaxed);

    for _ in 0..3 {
        e.reset();
        let mut pos = 0;
        while pos < frames {
            let n = 4096.min(frames - pos);
            e.push_interleaved(&input[2 * pos..2 * (pos + n)]).unwrap();
            pos += n;
            while e.pull_interleaved(&mut out) > 0 {}
        }
        e.set_params(p_b);
        e.push_interleaved(&input[..2 * 2048]).unwrap();
        while e.pull_interleaved(&mut out) > 0 {}
        e.finish();
        while e.pull_interleaved(&mut out) > 0 {}
        assert!(e.is_finished());
        td_segments_seen += e.stats().td_segments;
        e.set_params(p_a);
        // leave finished, reset next round
    }
    let after = ALLOCS.load(Ordering::Relaxed);
    let used = after - base;
    assert_eq!(used, 0, "engine allocated {used} times after new()");
    assert!(
        td_segments_seen > 0,
        "T24: no TD segments ran in the measured region"
    );

    // Dense coalesced click segments at the worst retention cell (α = 0.25) and the panic cell
    // (α = 0.6) with the largest push chunk: the grain/tail/retention path must stay allocation
    // free while the ring holds the required history (~2.6N + MAX_CHUNK).
    let dense_frames = 2 * 48_000usize;
    let mut dense = vec![0.0f32; 2 * dense_frames];
    let mut i = 0usize;
    while i < dense_frames {
        dense[2 * i] = 0.9;
        dense[2 * i + 1] = 0.9;
        i += 1920;
    }
    let base2 = ALLOCS.load(Ordering::Relaxed);
    let mut dense_segments = 0u64;
    for (pitch, tempo) in [(-12.0f32, 2.0f32), (-5.0, 1.25), (-12.0, 1.0)] {
        e.reset();
        e.set_params(Params {
            pitch_semitones: pitch,
            tempo_ratio: tempo,
        });
        let mut pos = 0;
        while pos < dense_frames {
            let n = 8192.min(dense_frames - pos);
            e.push_interleaved(&dense[2 * pos..2 * (pos + n)]).unwrap();
            pos += n;
            while e.pull_interleaved(&mut out) > 0 {}
        }
        e.finish();
        while e.pull_interleaved(&mut out) > 0 {}
        assert!(e.is_finished());
        dense_segments += e.stats().td_segments;
    }
    let used2 = ALLOCS.load(Ordering::Relaxed) - base2;
    assert_eq!(used2, 0, "dense-click path allocated {used2} times");
    assert!(dense_segments > 0, "dense-click path ran no TD segment");

    // HPS (doc 10 H9): tone bed + impulse clicks so both paths (masks, PV, grains + WSOLA) run
    // inside the measured region; reset / set_params / finish must stay allocation free.
    let hps_frames = 48_000usize;
    let mut hps_in = vec![0.0f32; 2 * hps_frames];
    for i in 0..hps_frames {
        let t = i as f64 * std::f64::consts::TAU / 48_000.0;
        let v = (0.15 * (t * 440.0).sin()) as f32;
        // a detuned pair above F_LOCK exercises the C4 split branch (coincident clean peaks)
        hps_in[2 * i] = v + (0.12 * (t * 2000.0).sin()) as f32;
        hps_in[2 * i + 1] = v + (0.12 * (t * 2002.0).sin()) as f32;
    }
    for k in 0..10 {
        let idx = (0.05 + 0.1 * k as f64) * 48_000.0;
        hps_in[2 * idx as usize] += 0.7;
        hps_in[2 * idx as usize + 1] += 0.7;
    }
    let base3 = ALLOCS.load(Ordering::Relaxed);
    let mut hps_seen = 0u64;
    let mut hps_cfg = Config::new(48_000);
    hps_cfg.auto_bypass = false;
    hps_cfg.transient_mode = soundapp_stretch::TransientMode::Hps;
    let mut he = StretchEngine::new(hps_cfg);
    he.set_params(Params {
        pitch_semitones: 0.0,
        tempo_ratio: 0.5,
    });
    let base3 = base3.max(ALLOCS.load(Ordering::Relaxed));
    for (pitch, tempo) in [(0.0f32, 0.5f32), (-5.0, 1.25), (7.0, 0.8)] {
        he.reset();
        he.set_params(Params {
            pitch_semitones: pitch,
            tempo_ratio: tempo,
        });
        let mut pos = 0;
        while pos < hps_frames {
            let n = 4096.min(hps_frames - pos);
            he.push_interleaved(&hps_in[2 * pos..2 * (pos + n)])
                .unwrap();
            pos += n;
            while he.pull_interleaved(&mut out) > 0 {}
        }
        he.finish();
        while he.pull_interleaved(&mut out) > 0 {}
        assert!(he.is_finished());
        hps_seen += he.stats().hps_frames;
    }
    // Dynamic alpha: 0.25 -> 4 -> 0.25 mid-stream exercises the pending-slot `p` trim and the
    // WSOLA re-anchor across the map discontinuity.
    let mut hi_alpha = false;
    let params_a = Params {
        pitch_semitones: -12.0,
        tempo_ratio: 2.0,
    };
    let params_b = Params {
        pitch_semitones: 12.0,
        tempo_ratio: 0.5,
    };
    he.reset();
    he.set_params(params_a);
    let mut pos = 0;
    while pos < hps_frames {
        let n = 2048.min(hps_frames - pos);
        he.push_interleaved(&hps_in[2 * pos..2 * (pos + n)])
            .unwrap();
        pos += n;
        if pos == 16_384 || pos == 32_768 {
            hi_alpha = !hi_alpha;
            he.set_params(if hi_alpha { params_b } else { params_a });
        }
        while he.pull_interleaved(&mut out) > 0 {}
    }
    he.finish();
    while he.pull_interleaved(&mut out) > 0 {}
    assert!(he.is_finished());
    hps_seen += he.stats().hps_frames;
    let used3 = ALLOCS.load(Ordering::Relaxed) - base3;
    assert_eq!(used3, 0, "HPS path allocated {used3} times");
    assert!(hps_seen > 0, "HPS path ran no frames");

    // HpsFix (doc 12 Stage 1: C2 gated peaks, C3 next-slot IF read, C4 narrow per-peak split):
    // same measured region — static cells plus a dynamic alpha step.
    hps_cfg.transient_mode = soundapp_stretch::TransientMode::HpsFix;
    let mut he_fix = StretchEngine::new(hps_cfg);
    he_fix.set_params(Params {
        pitch_semitones: 7.0,
        tempo_ratio: 0.8,
    });
    let base_fix = ALLOCS.load(Ordering::Relaxed);
    for (pitch, tempo) in [(0.0f32, 0.5f32), (-5.0, 1.25), (7.0, 0.8)] {
        he_fix.reset();
        he_fix.set_params(Params {
            pitch_semitones: pitch,
            tempo_ratio: tempo,
        });
        let mut pos = 0;
        while pos < hps_frames {
            let n = 4096.min(hps_frames - pos);
            he_fix
                .push_interleaved(&hps_in[2 * pos..2 * (pos + n)])
                .unwrap();
            pos += n;
            while he_fix.pull_interleaved(&mut out) > 0 {}
        }
        he_fix.finish();
        while he_fix.pull_interleaved(&mut out) > 0 {}
        assert!(he_fix.is_finished());
        hps_seen += he_fix.stats().hps_frames;
    }
    let mut hi_alpha_fix = false;
    he_fix.reset();
    he_fix.set_params(params_a);
    let mut pos = 0;
    while pos < hps_frames {
        let n = 2048.min(hps_frames - pos);
        he_fix
            .push_interleaved(&hps_in[2 * pos..2 * (pos + n)])
            .unwrap();
        pos += n;
        if pos == 16_384 || pos == 32_768 {
            hi_alpha_fix = !hi_alpha_fix;
            he_fix.set_params(if hi_alpha_fix { params_b } else { params_a });
        }
        while he_fix.pull_interleaved(&mut out) > 0 {}
    }
    he_fix.finish();
    while he_fix.pull_interleaved(&mut out) > 0 {}
    assert!(he_fix.is_finished());
    hps_seen += he_fix.stats().hps_frames;
    let used_fix = ALLOCS.load(Ordering::Relaxed) - base_fix;
    assert_eq!(used_fix, 0, "HPS-Fix path allocated {used_fix} times");
    assert!(hps_seen > 0, "HPS-Fix path ran no frames");

    // RTPGHI (doc 14): same measured region — static cells plus a dynamic alpha step, with
    // detuned stereo partials so the reference-channel flips run inside the heap integration.
    hps_cfg.transient_mode = soundapp_stretch::TransientMode::Rtpghi;
    let mut he_rt = StretchEngine::new(hps_cfg);
    he_rt.set_params(Params {
        pitch_semitones: 7.0,
        tempo_ratio: 0.8,
    });
    let base_rt = ALLOCS.load(Ordering::Relaxed);
    let mut rt_seen = 0u64;
    for (pitch, tempo) in [(0.0f32, 0.5f32), (-5.0, 1.25), (7.0, 0.8)] {
        he_rt.reset();
        he_rt.set_params(Params {
            pitch_semitones: pitch,
            tempo_ratio: tempo,
        });
        let mut pos = 0;
        while pos < hps_frames {
            let n = 4096.min(hps_frames - pos);
            he_rt
                .push_interleaved(&hps_in[2 * pos..2 * (pos + n)])
                .unwrap();
            pos += n;
            while he_rt.pull_interleaved(&mut out) > 0 {}
        }
        he_rt.finish();
        while he_rt.pull_interleaved(&mut out) > 0 {}
        assert!(he_rt.is_finished());
        rt_seen += he_rt.stats().frames_synthesised;
    }
    let mut hi_alpha_rt = false;
    he_rt.reset();
    he_rt.set_params(params_a);
    let mut pos = 0;
    while pos < hps_frames {
        let n = 2048.min(hps_frames - pos);
        he_rt
            .push_interleaved(&hps_in[2 * pos..2 * (pos + n)])
            .unwrap();
        pos += n;
        if pos == 16_384 || pos == 32_768 {
            hi_alpha_rt = !hi_alpha_rt;
            he_rt.set_params(if hi_alpha_rt { params_b } else { params_a });
        }
        while he_rt.pull_interleaved(&mut out) > 0 {}
    }
    he_rt.finish();
    while he_rt.pull_interleaved(&mut out) > 0 {}
    assert!(he_rt.is_finished());
    rt_seen += he_rt.stats().frames_synthesised;
    let used_rt = ALLOCS.load(Ordering::Relaxed) - base_rt;
    assert_eq!(used_rt, 0, "RTPGHI path allocated {used_rt} times");
    assert!(rt_seen > 0, "RTPGHI path ran no frames");
}

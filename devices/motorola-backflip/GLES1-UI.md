# EXILE OS UI on OpenGL ES 1.x (Adreno 130 devices)

MSM7201A-class devices (HTC Dream, Motorola Backflip) have an **Adreno 130**:
a fixed-function, tile-based rasteriser with **no vertex or fragment shaders**.
The open driver stack (`htcdreamfulldriverdecomp/adreno130-mesa`) exposes it
as a real OpenGL ES 1.1 (`libhw130` + Mesa `a130` gallium driver + `egl-a130`,
verified bit-exact against the vendor blob).

The current shell assumes none of this. Everything in this file is what has
to change to run the UI there.

## What the shell assumes today

| Assumption | Where | On a130 |
|---|---|---|
| GPU UI = Slint `renderer-femtovg` (shader-based vg) | `shell/Cargo.toml` `device` feature | impossible: femtovg emits GLSL ES |
| GPU UI = Slint `renderer-skia-opengl` | `device-skia` feature | impossible: Skia GL is GLES2+ |
| App GL buffers arrive as dmabuf, imported with `eglCreateImageKHR` / `glEGLImageTargetTexture2DOES` | `ctl_wl.rs` ~1309 | no GLES2 clients exist; a130 EGL allocates CPU/pool buffers |
| Display = DRM/KMS (`i-slint-backend-linuxkms`) | `device` feature | MSM7201A has no KMS: DMA2/MDDI is `fb0` (`FB_MSM7201A_DMA2`) |
| App frames composited by the Slint scene (borrowed GL textures) | `ctl_wl.rs` | needs a GLES1 compositor instead |

The GPU-side pieces already exist:

- mainline `drivers/misc/adreno130.c`: `/dev/hw3d`, `/dev/pmem_gpu0/1`,
  `A130_POOL_PRESENT` (damage-rect copy of a pool screen to `fb0`) and
  `A130_POOL_PRESENT_ROT` (same, quarter-rotated), all CPU-free of readback;
- `egl-a130`: EGL 1.4 + full ES 1.1, window surface = the framebuffer,
  `A130_PROF` frame timing, rotation via env;
- drop-in `libEGL.so.1` / `libGLESv1_CM.so.1` (`tools/build-dyn.sh`),
  proven with unmodified dynamic binaries (hgl-demo 111 fps vs the blob's 34).

## Phases

### Phase 1 — fbdev display backend (CPU pixels, no GPU)

Slint's **software renderer** already works (`CHEIP_RENDERER=software`,
`screens` feature); what is missing is a place to put the pixels: the
vendored `i-slint-backend-linuxkms` talks KMS (`drmModeAddFB`, plane flips).
Patch it to fall back to **fbdev**: open `/dev/fb0`, mmap it, double-buffer
in a second allocation, `FBIOPAN_DISPLAY` where the controller supports it
(DMA2 fb is simple: blit the front copy, or page-flip by re-pointing
`smem_start` if we own the console handover). This alone makes the shell
run on the Backflip at 320x480 — on the CPU only.
Screen rotation rides along later as a present-time option (Phase 2).

### Phase 2 — GPU present for the whole frame

Wrap the final frame in the a130 pipeline instead of CPU-copying it:

- the frame lives in a pool buffer (mmap of `/dev/pmem_gpu1`);
- Slint software-renders its damage into it as today;
- present = `A130_POOL_PRESENT` with the Slint damage rectangles — the
  kernel walks a *cached* mapping and the MDP/EBI does the rest;
- `A130_POOL_PRESENT_ROT` gives free 90/270 rotation (the shell wants
  landscape apps on the portrait panel without re-rendering).

No GLES calls at all in this phase; it is present + rotation offload.

### Phase 3 — GLES1 compositor for app layers

The end state the `wl.rs` comments already describe ("GPU buffers are shown
as textures without a copy when the shell draws with the GPU"), done on
fixed-function:

- a `render::gles1` module owns one `egl-a130` window surface;
- each wl_shm surface keeps a GL texture, updated with `glTexSubImage2D`
  per damage rect (the exact policy `wl.rs` has today for CPU copy
  avoidance — move it from the Slint texture path to GL);
- the Slint UI renders **without** the app-window contents (transparent
  holes: software renderer writes RGB0 pixels + the app layer list);
- final pass per frame: fullscreen quad from the UI buffer texture, then
  one alpha-blended quad per visible app surface (`glScissor` for crop,
  no shaders needed: `GL_MODULATE` + blend), then swap;
- `BorrowedOpenGLTexture` and the dmabuf/`EGLImage` import in `ctl_wl.rs`
  stay behind a runtime check for GLES2; on a130 they are not used.

Android/Waydroid and web content (cheip-web/WPE) remain CPU clients
(shm); that is the same situation as the Lumia when WebGL is off.

### Phase 4 — (stretch) GLES2 emulation for GL clients

If a real GLES2 client ever matters (WebRender, skia GPU): emulate the
needed subset on fixed-function — GLshack did exactly this for Android
(GLES2-on-GLES1: vertex through modelview matrices, fragment ops as
texture-env combiners, a small set of recognized shader patterns). Slint
femtovg uses only a handful of shader programs, so a "femtovg-on-GL1"
shim is tractable — but Phases 1-3 need none of it, so treat as optional.

## Work order

1. `vendor/i-slint-backend-linuxkms`: fbdev fallback (Phase 1) — test on
   Backflip mainline (`motus-mainline.img`, `fb0` up at boot).
2. `shell`: present via `A130_POOL_PRESENT[_ROT]` behind
   `CHEIP_RENDERER=gles1` (Phase 2).
3. `shell/src/wl.rs` + `ctl_wl.rs`: GLES1 compositor (Phase 3).
4. numbers per phase: `A130_PROF=1`, `/proc/adreno130` (busy/present %).

Everything a130-specific stays in `devices/<codename>/` kernel patches and
the runtime env switch; the shell never checks the board (see PORTING.md).

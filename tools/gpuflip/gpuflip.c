/*
 * EXILE OS: test the GPU straight to the screen, no copies.
 *
 * The Adreno 305B renders into a buffer of its VRAM carveout. Without an
 * IOMMU the GPU address of a buffer is its physical address, so the display
 * pipe the UEFI left running (MDP5 RGB_0, video mode) can scan that buffer
 * out directly: write its address into the pipe and flush, exactly what
 * lk2nd does when it moves the boot splash. Then flip between two buffers.
 *
 * Shows red, green, blue, then a moving bar for 2 seconds, measures the frame
 * rate, and puts the original framebuffer back. Output goes to stdout.
 */
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES2/gl2.h>
#include <gbm.h>
#include <xf86drm.h>
#include <drm_fourcc.h>

/* msm uapi, kernel 6.16 (libdrm's copy can be older) */
struct cheip_msm_gem_info {
	uint32_t handle;
	uint32_t info;
	uint64_t value;
	uint32_t len;
	uint32_t pad;
};
#define CHEIP_MSM_INFO_GET_IOVA 0x01
#define CHEIP_IOCTL_MSM_GEM_INFO DRM_IOWR(DRM_COMMAND_BASE + 0x03, struct cheip_msm_gem_info)

/* MDP5 registers on MSM8226 (lk2nd platform/msm8226 iomap + mdp5.h) */
#define MDP_BASE 0xfd900000u
#define RGB0 0x1e00u
#define SRC0_ADDR 0x14u
#define SRC_YSTRIDE 0x24u
#define CTL0_FLUSH (0x600u + 0x18u)
#define FLUSH_RGB0 (1u << 3)

#define W 720
#define H 1280

static volatile uint32_t *mdp;

static void flip(uint32_t addr, uint32_t stride)
{
	mdp[(RGB0 + SRC_YSTRIDE) / 4] = stride;
	mdp[(RGB0 + SRC0_ADDR) / 4] = addr;
	mdp[CTL0_FLUSH / 4] = FLUSH_RGB0;
}

static double now(void)
{
	struct timespec t;
	clock_gettime(CLOCK_MONOTONIC, &t);
	return t.tv_sec + t.tv_nsec / 1e9;
}

static uint64_t iova_of(int fd, struct gbm_bo *bo)
{
	struct cheip_msm_gem_info req = {
		.handle = gbm_bo_get_handle(bo).u32,
		.info = CHEIP_MSM_INFO_GET_IOVA,
	};
	if (drmIoctl(fd, CHEIP_IOCTL_MSM_GEM_INFO, &req)) {
		perror("MSM_INFO_GET_IOVA");
		return 0;
	}
	return req.value;
}

int main(void)
{
	int fd = open("/dev/dri/renderD128", O_RDWR | O_CLOEXEC);
	if (fd < 0) { perror("renderD128"); return 1; }
	struct gbm_device *gbm = gbm_create_device(fd);
	if (!gbm) { puts("gbm_create_device failed"); return 1; }

	uint64_t mod = DRM_FORMAT_MOD_LINEAR;
	struct gbm_surface *surf = gbm_surface_create_with_modifiers2(gbm, W, H,
		GBM_FORMAT_XRGB8888, &mod, 1, GBM_BO_USE_RENDERING);
	if (!surf) {
		puts("linear surface refused, trying plain");
		surf = gbm_surface_create(gbm, W, H, GBM_FORMAT_XRGB8888, GBM_BO_USE_RENDERING);
	}
	if (!surf) { puts("gbm_surface_create failed"); return 1; }

	PFNEGLGETPLATFORMDISPLAYEXTPROC get_dpy =
		(void *)eglGetProcAddress("eglGetPlatformDisplayEXT");
	EGLDisplay dpy = get_dpy(EGL_PLATFORM_GBM_KHR, gbm, NULL);
	if (!eglInitialize(dpy, NULL, NULL)) { puts("eglInitialize failed"); return 1; }
	eglBindAPI(EGL_OPENGL_ES_API);
	EGLint cattr[] = { EGL_SURFACE_TYPE, EGL_WINDOW_BIT, EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8,
		EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 0, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE };
	EGLConfig cfgs[64]; EGLint n = 0, pick = -1;
	eglChooseConfig(dpy, cattr, cfgs, 64, &n);
	for (int i = 0; i < n; i++) {
		EGLint id;
		eglGetConfigAttrib(dpy, cfgs[i], EGL_NATIVE_VISUAL_ID, &id);
		if (id == GBM_FORMAT_XRGB8888) { pick = i; break; }
	}
	if (pick < 0) { printf("no XRGB8888 EGL config (%d configs)\n", n); return 1; }
	EGLint ctxa[] = { EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE };
	EGLContext ctx = eglCreateContext(dpy, cfgs[pick], EGL_NO_CONTEXT, ctxa);
	EGLSurface es = eglCreateWindowSurface(dpy, cfgs[pick], (EGLNativeWindowType)surf, NULL);
	if (!eglMakeCurrent(dpy, es, es, ctx)) { puts("eglMakeCurrent failed"); return 1; }
	printf("GL: %s, %s\n", glGetString(GL_RENDERER), glGetString(GL_VERSION));

	int mem = open("/dev/mem", O_RDWR | O_SYNC);
	if (mem < 0) { perror("/dev/mem"); return 1; }
	mdp = mmap(NULL, 0x3000, PROT_READ | PROT_WRITE, MAP_SHARED, mem, MDP_BASE);
	if (mdp == MAP_FAILED) { perror("mmap MDP"); return 1; }
	uint32_t old_addr = mdp[(RGB0 + SRC0_ADDR) / 4];
	uint32_t old_stride = mdp[(RGB0 + SRC_YSTRIDE) / 4];
	printf("screen now: address %#x, stride %u\n", old_addr, old_stride);
	if (!old_addr) { puts("RGB_0 pipe not active, giving up"); return 1; }

	struct gbm_bo *prev = NULL;
	const float colors[3][3] = { {1, 0, 0}, {0, 1, 0}, {0, 0, 1} };
	for (int c = 0; c < 3; c++) {
		glClearColor(colors[c][0], colors[c][1], colors[c][2], 1);
		glClear(GL_COLOR_BUFFER_BIT);
		eglSwapBuffers(dpy, es);
		struct gbm_bo *bo = gbm_surface_lock_front_buffer(surf);
		uint64_t a = iova_of(fd, bo);
		uint32_t st = gbm_bo_get_stride(bo);
		if (c == 0) printf("buffer: address %#llx, stride %u, modifier %#llx\n",
			(unsigned long long)a, st, (unsigned long long)gbm_bo_get_modifier(bo));
		if (!a || a >> 32) { puts("no usable buffer address"); flip(old_addr, old_stride); return 1; }
		flip((uint32_t)a, st);
		usleep(700000);
		if (prev) gbm_surface_release_buffer(surf, prev);
		prev = bo;
	}

	/* Moving bar: how many frames a second the GPU path gives */
	int frames = 0;
	double t0 = now();
	glEnable(GL_SCISSOR_TEST);
	while (now() - t0 < 2.0) {
		int x = (int)((now() - t0) / 2.0 * (W - 120));
		glScissor(0, 0, W, H);
		glClearColor(0.05f, 0.07f, 0.09f, 1);
		glClear(GL_COLOR_BUFFER_BIT);
		glScissor(x, 0, 120, H);
		glClearColor(0.5f, 0.84f, 0.78f, 1);
		glClear(GL_COLOR_BUFFER_BIT);
		eglSwapBuffers(dpy, es);
		struct gbm_bo *bo = gbm_surface_lock_front_buffer(surf);
		flip((uint32_t)iova_of(fd, bo), gbm_bo_get_stride(bo));
		if (prev) gbm_surface_release_buffer(surf, prev);
		prev = bo;
		frames++;
	}
	printf("moving bar: %.1f frames per second\n", frames / (now() - t0));

	flip(old_addr, old_stride);
	usleep(100000);
	puts("screen restored");
	return 0;
}

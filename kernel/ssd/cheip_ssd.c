// SPDX-License-Identifier: GPL-2.0
/*
 * cheip_ssd: asks the Lumia's TrustZone to decrypt Nokia SSD images.
 *
 * Windows Phone keeps the modem firmware (MBA and modem) encrypted with
 * Qualcomm "secure software download" (SSD, AES-128-CBC, the key wrapped for
 * the TrustZone). Only the TrustZone can decrypt it, through the SSD service
 * of the legacy SCM interface (the same calls Qualcomm's LK bootloader
 * makes: parse metadata, then decrypt fragments). /dev/cheip_ssd lets a
 * root tool run those calls once to produce plain firmware files.
 */
#include <linux/arm-smccc.h>
#include <linux/clk.h>
#include <linux/of.h>
#include <linux/of_clk.h>
#include <linux/delay.h>
#include <linux/dma-mapping.h>
#include <linux/fs.h>
#include <linux/miscdevice.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/slab.h>
#include <linux/uaccess.h>

#define SCM_SVC_INFO 0x06
#define SCM_INFO_IS_CALL_AVAIL 0x01
#define SCM_SVC_SSD 0x07
#define SSD_PROTECT_KEYSTORE_ID 0x05
#define SSD_PARSE_MD_ID 0x06
#define SSD_DECRYPT_IMG_FRAG_ID 0x07
#define SCM_INTERRUPTED 1

#define BUF_SIZE (512 * 1024)

struct cheip_ssd_io {
	__u32 op;	/* 0 info, 1 parse metadata, 2 decrypt fragment, 3 protect keystore */
	__u32 len;	/* bytes in data */
	__u32 ctx;	/* metadata context (decrypt) */
	__u32 last;	/* last fragment (decrypt) */
	__u32 ret;	/* SCM return */
	__u32 status;	/* TZ status */
	__u32 out1;	/* parse: context id; info: availability of parse */
	__u32 out2;	/* parse: offset of the end of the metadata; info: decrypt */
	__u64 data;	/* user buffer, read and written back */
};
#define CHEIP_SSD_IOC _IOWR('S', 1, struct cheip_ssd_io)

struct legacy_cmd {
	__le32 len;
	__le32 buf_offset;
	__le32 resp_hdr_offset;
	__le32 id;
	__le32 buf[];
};
struct legacy_rsp {
	__le32 len;
	__le32 buf_offset;
	__le32 is_complete;
};

static DEFINE_MUTEX(lock);

/*
 * The TrustZone decrypts with the crypto engine CE1: its clocks must run
 * (Qualcomm's LK turns them on around every SSD call). Without them the
 * first SSD call hung the whole phone (04/12). gcc-msm8974 indices
 */
#define CE1_CLK_SRC 60
#define GCC_CE1_AHB_CLK 140
#define GCC_CE1_AXI_CLK 141
#define GCC_CE1_CLK 142
static struct clk *ce[4];
static const int ce_id[4] = { CE1_CLK_SRC, GCC_CE1_CLK, GCC_CE1_AHB_CLK, GCC_CE1_AXI_CLK };

static int ce_on(void)
{
	struct device_node *gcc = of_find_compatible_node(NULL, NULL, "qcom,gcc-msm8226");
	int i, ret;

	if (!gcc)
		return -ENODEV;
	for (i = 0; i < 4; i++) {
		struct of_phandle_args a = { .np = gcc, .args_count = 1, .args = { ce_id[i] } };

		ce[i] = of_clk_get_from_provider(&a);
		if (IS_ERR(ce[i])) {
			ret = PTR_ERR(ce[i]);
			ce[i] = NULL;
			pr_err("cheip_ssd: CE1 clock %d: %d\n", ce_id[i], ret);
			of_node_put(gcc);
			return ret;
		}
	}
	of_node_put(gcc);
	clk_set_rate(ce[0], 100000000);
	for (i = 0; i < 4; i++) {
		ret = clk_prepare_enable(ce[i]);
		if (ret) {
			pr_err("cheip_ssd: CE1 clock %d on: %d\n", ce_id[i], ret);
			return ret;
		}
	}
	udelay(10);
	pr_info("cheip_ssd: CE1 clocks on, core at %lu Hz\n", clk_get_rate(ce[1]));
	return 0;
}

static void ce_off(void)
{
	int i;

	for (i = 3; i >= 0; i--) {
		if (ce[i]) {
			clk_disable_unprepare(ce[i]);
			clk_put(ce[i]);
			ce[i] = NULL;
		}
	}
}
static struct miscdevice ssd_dev;
static void *buf;	/* payload, coherent: the TrustZone sees it as we do */
static dma_addr_t buf_phys;
static void *cbuf;	/* the SCM command */
static dma_addr_t cbuf_phys;

/* one legacy SCM call (arm32, "smc legacy" convention on this TrustZone) */
static int scm_legacy(u32 svc, u32 cmd, const void *req, size_t req_len, void *rsp, size_t rsp_len)
{
	struct legacy_cmd *c = cbuf;
	struct legacy_rsp *r;
	size_t alloc = sizeof(*c) + req_len + sizeof(*r) + rsp_len;
	struct arm_smccc_res res;
	int context_id;
	int tries = 0;
	unsigned long flags;

	if (alloc > PAGE_SIZE)
		return -EINVAL;
	memset(c, 0, alloc);
	c->len = cpu_to_le32(alloc);
	c->buf_offset = cpu_to_le32(sizeof(*c));
	c->resp_hdr_offset = cpu_to_le32(sizeof(*c) + req_len);
	c->id = cpu_to_le32((svc << 10) | (cmd & 0x3ff));
	if (req)
		memcpy(c->buf, req, req_len);
	r = (void *)c + sizeof(*c) + req_len;
	wmb();
	/*
	 * Interrupts off around the call, as in LK: a long decrypt interrupted
	 * by the timer came back "interrupted" and started over, forever (the
	 * second hang, 04/12)
	 */
	/*
	 * Bounded: an unknown command that keeps answering "interrupted" spun a
	 * core with interrupts off all night (05/12, battery 100 to 1 in 6 h)
	 */
	local_irq_save(flags);
	tries = 0;
	do {
		arm_smccc_smc(1, (unsigned long)&context_id, cbuf_phys, 0, 0, 0, 0, 0, &res);
	} while (res.a0 == SCM_INTERRUPTED && ++tries < 100000);
	local_irq_restore(flags);
	if (res.a0 == SCM_INTERRUPTED)
		return -ETIMEDOUT;
	tries = 0;
	if (res.a0)
		return (int)res.a0;
	while (!READ_ONCE(r->is_complete)) {
		if (++tries > 1000000)
			return -ETIMEDOUT;
		cpu_relax();
	}
	rmb();
	if (rsp)
		memcpy(rsp, (void *)r + le32_to_cpu(r->buf_offset), rsp_len);
	return 0;
}

static long ssd_ioctl(struct file *f, unsigned int cmd, unsigned long arg)
{
	struct cheip_ssd_io io;
	void __user *ud;
	long ret = 0;

	if (cmd != CHEIP_SSD_IOC)
		return -ENOTTY;
	if (copy_from_user(&io, (void __user *)arg, sizeof(io)))
		return -EFAULT;
	if (io.len > BUF_SIZE)
		return -E2BIG;
	ud = u64_to_user_ptr(io.data);
	mutex_lock(&lock);
	if (io.len && copy_from_user(buf, ud, io.len)) {
		ret = -EFAULT;
		goto out;
	}
	switch (io.op) {
	case 0: {
		__le32 q[1], a[1] = { 0 };

		q[0] = cpu_to_le32((SCM_SVC_SSD << 10) | SSD_PARSE_MD_ID);
		io.ret = scm_legacy(SCM_SVC_INFO, SCM_INFO_IS_CALL_AVAIL, q, sizeof(q), a, sizeof(a));
		io.out1 = le32_to_cpu(a[0]);
		q[0] = cpu_to_le32((SCM_SVC_SSD << 10) | SSD_DECRYPT_IMG_FRAG_ID);
		a[0] = 0;
		scm_legacy(SCM_SVC_INFO, SCM_INFO_IS_CALL_AVAIL, q, sizeof(q), a, sizeof(a));
		io.out2 = le32_to_cpu(a[0]);
		break;
	}
	case 1: {
		/* the metadata is at the start of the buffer: growing lengths
		 * until the TrustZone has read all of it (as LK does) */
		__le32 q[2], a[3];
		u32 l = min_t(u32, io.len, 128);

		for (;;) {
			q[0] = cpu_to_le32(l);
			q[1] = cpu_to_le32((u32)buf_phys);
			memset(a, 0, sizeof(a));
			io.ret = scm_legacy(SCM_SVC_SSD, SSD_PARSE_MD_ID, q, sizeof(q), a, sizeof(a));
			io.status = le32_to_cpu(a[0]);
			if (io.ret || io.status != 6 /* parsing incomplete */ || l >= io.len)
				break;
			l = min_t(u32, l * 2, io.len);
		}
		io.out1 = le32_to_cpu(a[1]);
		io.out2 = le32_to_cpu(a[2]) - (u32)buf_phys;
		break;
	}
	case 2: {
		__le32 q[4], a[1] = { 0 };

		q[0] = cpu_to_le32(io.ctx);
		q[1] = cpu_to_le32(io.last);
		q[2] = cpu_to_le32(io.len);
		q[3] = cpu_to_le32((u32)buf_phys);
		io.ret = scm_legacy(SCM_SVC_SSD, SSD_DECRYPT_IMG_FRAG_ID, q, sizeof(q), a, sizeof(a));
		io.status = le32_to_cpu(a[0]);
		if (!io.ret && io.len && copy_to_user(ud, buf, io.len))
			ret = -EFAULT;
		break;
	}
	case 3: {
		__le32 q[2], a[1] = { 0 };

		q[0] = cpu_to_le32((u32)buf_phys);
		q[1] = cpu_to_le32(io.len);
		io.ret = scm_legacy(SCM_SVC_SSD, SSD_PROTECT_KEYSTORE_ID, q, sizeof(q), a, sizeof(a));
		io.status = le32_to_cpu(a[0]);
		break;
	}
	case 5: {
		/* SSD command 8 (decrypt an ELF segment fragment?): guessed
		 * layouts, out1 = segment number, status = layout */
		__le32 q[5], a[1] = { 0 };
		u32 seg = io.out1, v = io.status;
		u32 p = (u32)buf_phys;

		if (v == 0) {
			q[0] = io.ctx; q[1] = seg; q[2] = io.last; q[3] = io.len; q[4] = p;
		} else if (v == 1) {
			q[0] = io.ctx; q[1] = io.last; q[2] = io.len; q[3] = p; q[4] = seg;
		} else {
			q[0] = io.ctx; q[1] = seg; q[2] = io.len; q[3] = p; q[4] = io.last;
		}
		io.ret = scm_legacy(SCM_SVC_SSD, 8, q, sizeof(q), a, sizeof(a));
		io.status = le32_to_cpu(a[0]);
		if (!io.ret && io.len && copy_to_user(ud, buf, io.len))
			ret = -EFAULT;
		break;
	}
	case 6: {
		/*
		 * SSD service only (never another service: 8 blows fuses): six
		 * request words given at the start of the buffer, 0xF00DF00D
		 * stands for the address of the data at buffer + 64
		 */
		__le32 q[6], a[2] = { 0 };
		u32 *w = buf;
		int k;

		if (io.len < 64 || io.last < 1 || io.last > 15) {
			ret = -EINVAL;
			break;
		}
		for (k = 0; k < 6; k++)
			q[k] = cpu_to_le32(w[k] == 0xF00DF00D ? (u32)buf_phys + 64 : w[k]);
		io.ret = scm_legacy(SCM_SVC_SSD, io.last, q, sizeof(q), a, sizeof(a));
		io.status = le32_to_cpu(a[0]);
		io.out1 = le32_to_cpu(a[1]);
		if (!io.ret && copy_to_user(ud, buf, io.len))
			ret = -EFAULT;
		break;
	}
	case 4: {
		/* is call (ctx = service, last = command) available? */
		__le32 q[1], a[1] = { 0 };

		q[0] = cpu_to_le32((io.ctx << 10) | (io.last & 0x3ff));
		io.ret = scm_legacy(SCM_SVC_INFO, SCM_INFO_IS_CALL_AVAIL, q, sizeof(q), a, sizeof(a));
		io.out1 = le32_to_cpu(a[0]);
		break;
	}
	default:
		ret = -EINVAL;
	}
	if (!ret && copy_to_user((void __user *)arg, &io, sizeof(io)))
		ret = -EFAULT;
out:
	mutex_unlock(&lock);
	return ret;
}

static const struct file_operations ssd_fops = {
	.owner = THIS_MODULE,
	.unlocked_ioctl = ssd_ioctl,
};

static int __init ssd_init(void)
{
	struct device *d;
	int ret;

	ssd_dev.minor = MISC_DYNAMIC_MINOR;
	ssd_dev.name = "cheip_ssd";
	ssd_dev.fops = &ssd_fops;
	ssd_dev.mode = 0600;
	ret = ce_on();
	if (ret) {
		ce_off();
		return ret;
	}
	ret = misc_register(&ssd_dev);
	if (ret) {
		ce_off();
		return ret;
	}
	d = ssd_dev.this_device;
	d->coherent_dma_mask = DMA_BIT_MASK(32);
	d->dma_mask = &d->coherent_dma_mask;
	buf = dma_alloc_coherent(d, BUF_SIZE, &buf_phys, GFP_KERNEL);
	cbuf = dma_alloc_coherent(d, PAGE_SIZE, &cbuf_phys, GFP_KERNEL);
	if (!buf || !cbuf) {
		if (buf)
			dma_free_coherent(d, BUF_SIZE, buf, buf_phys);
		if (cbuf)
			dma_free_coherent(d, PAGE_SIZE, cbuf, cbuf_phys);
		misc_deregister(&ssd_dev);
		ce_off();
		return -ENOMEM;
	}
	pr_info("cheip_ssd: buffer at %pad, command at %pad\n", &buf_phys, &cbuf_phys);
	return 0;
}

static void __exit ssd_exit(void)
{
	struct device *d = ssd_dev.this_device;

	dma_free_coherent(d, BUF_SIZE, buf, buf_phys);
	dma_free_coherent(d, PAGE_SIZE, cbuf, cbuf_phys);
	misc_deregister(&ssd_dev);
	ce_off();
}

module_init(ssd_init);
module_exit(ssd_exit);
MODULE_DESCRIPTION("EXILE OS: TrustZone SSD decryption of the Lumia modem firmware");
MODULE_LICENSE("GPL");

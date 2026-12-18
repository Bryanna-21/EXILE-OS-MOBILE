# Out-of-tree q6voice (CS voice over ADSP) for EXILE OS on the Lumia 735.
# Ported from msm8916-mainline, with SLIMBUS_0 mixers for the WCD9306.
ccflags-y += -fno-stack-protector -I$(src)/include -I$(srctree)/sound/soc/qcom/qdsp6
obj-m += q6voice-common.o q6cvp.o q6cvs.o q6mvm.o q6voice.o q6voice-dai.o

obj-m := cheip_ssd.o
# the phone kernel (Alpine clang) has the global stack canary, not the
# per-task one this compiler would pick: no stack protector in this module
ccflags-y += -fno-stack-protector

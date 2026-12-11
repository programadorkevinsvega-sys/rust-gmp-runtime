use std::arch::{asm, global_asm};

global_asm!(
    r#"
    .text
    .globl oxido_test_stack_pointer
    .type oxido_test_stack_pointer,@function
oxido_test_stack_pointer:
    mov rax, rsp
    ret
    .size oxido_test_stack_pointer, .-oxido_test_stack_pointer

    .globl oxido_test_run_context_probe
    .type oxido_test_run_context_probe,@function
oxido_test_run_context_probe:
    push rbx
    push rbp
    push r12
    push r13
    push r14
    push r15
    sub rsp, 8
    mov r10, rdi
    mov r11, rsi
    movabs rbx, 0x1122334455667788
    movabs rbp, 0x2233445566778899
    movabs r12, 0x33445566778899aa
    movabs r13, 0x445566778899aabb
    movabs r14, 0x5566778899aabbcc
    movabs r15, 0x66778899aabbccdd
    mov rdi, r10
    mov rsi, r11
    call oxido_context_switch
    xor eax, eax
    movabs r10, 0x1122334455667788
    cmp rbx, r10
    jne 1f
    or eax, 1
1:
    movabs r10, 0x2233445566778899
    cmp rbp, r10
    jne 2f
    or eax, 2
2:
    movabs r10, 0x33445566778899aa
    cmp r12, r10
    jne 3f
    or eax, 4
3:
    movabs r10, 0x445566778899aabb
    cmp r13, r10
    jne 4f
    or eax, 8
4:
    movabs r10, 0x5566778899aabbcc
    cmp r14, r10
    jne 5f
    or eax, 16
5:
    movabs r10, 0x66778899aabbccdd
    cmp r15, r10
    jne 6f
    or eax, 32
6:
    add rsp, 8
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbp
    pop rbx
    ret
    .size oxido_test_run_context_probe, .-oxido_test_run_context_probe


    .globl oxido_test_context_bootstrap
    .type oxido_test_context_bootstrap,@function
oxido_test_context_bootstrap:
    mov rdi, [r12 + 8]
    mov rsi, [r12]
    sub rsp, 8
    call oxido_context_switch
    ud2
    .size oxido_test_context_bootstrap, .-oxido_test_context_bootstrap
    "#
);

unsafe extern "C" {
    pub(super) fn oxido_test_stack_pointer() -> usize;
    pub(super) fn oxido_test_run_context_probe(
        scheduler: *mut super::machine::MachineContext,
        routine: *const super::machine::MachineContext,
    ) -> u32;
    fn oxido_test_context_bootstrap();
}

pub(super) fn context_bootstrap_address() -> usize {
    oxido_test_context_bootstrap as usize
}

#[path = "abi_test_support/fp.rs"]
mod fp;

pub(crate) use fp::{read_test_control_words, set_test_rounding_toward_zero};
pub(super) use fp::FpControlGuard;

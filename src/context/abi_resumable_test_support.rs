use std::arch::global_asm;

global_asm!(
    r#"
    .globl oxido_test_call_preserving_registers
    .type oxido_test_call_preserving_registers,@function
oxido_test_call_preserving_registers:
    push rbx
    push rbp
    push r12
    push r13
    push r14
    push r15
    sub rsp, 8
    movabs rbx, 0x1122334455667788
    movabs rbp, 0x2233445566778899
    movabs r12, 0x33445566778899aa
    movabs r13, 0x445566778899aabb
    movabs r14, 0x5566778899aabbcc
    movabs r15, 0x66778899aabbccdd
    call rdi
    xor eax, eax
    movabs r10, 0x1122334455667788
    cmp rbx, r10
    jne 7f
    or eax, 1
7:
    movabs r10, 0x2233445566778899
    cmp rbp, r10
    jne 8f
    or eax, 2
8:
    movabs r10, 0x33445566778899aa
    cmp r12, r10
    jne 9f
    or eax, 4
9:
    movabs r10, 0x445566778899aabb
    cmp r13, r10
    jne 10f
    or eax, 8
10:
    movabs r10, 0x5566778899aabbcc
    cmp r14, r10
    jne 11f
    or eax, 16
11:
    movabs r10, 0x66778899aabbccdd
    cmp r15, r10
    jne 12f
    or eax, 32
12:
    add rsp, 8
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbp
    pop rbx
    ret
    .size oxido_test_call_preserving_registers, .-oxido_test_call_preserving_registers

    .globl oxido_test_switch_abi_probe
    .type oxido_test_switch_abi_probe,@function
oxido_test_switch_abi_probe:
    sub rsp, 8
    lea rcx, [rsp - 136]
    movabs rax, 0x6a09e667f3bcc909
    mov r8d, 16
15:
    mov [rcx], rax
    add rcx, 8
    dec r8d
    jnz 15b
    std
    call oxido_context_switch
    pushfq
    pop rdx
    xor r9d, r9d
    test rdx, 0x400
    jnz 16f
    or r9d, 2
16:
    lea rcx, [rsp - 136]
    movabs rax, 0x6a09e667f3bcc909
    mov r8d, 16
17:
    cmp [rcx], rax
    jne 18f
    add rcx, 8
    dec r8d
    jnz 17b
    or r9d, 1
18:
    mov eax, r9d
    cld
    add rsp, 8
    ret
    .size oxido_test_switch_abi_probe, .-oxido_test_switch_abi_probe
    "#
);

unsafe extern "C" {
    pub(super) fn oxido_test_call_preserving_registers(callback: extern "C" fn()) -> u32;
    pub(super) fn oxido_test_switch_abi_probe(
        from: *mut super::machine::MachineContext,
        to: *const super::machine::MachineContext,
    ) -> u32;
}

//! What CPUID says about the processor: maker, brand string and signature.

use spectrack_core::cpu::CpuId;
use std::arch::x86_64::{__cpuid, CpuidResult};

/// Leaves 0x80000002 to 0x80000004 hold the brand string, 16 bytes each.
const BRAND_LEAVES: std::ops::RangeInclusive<u32> = 0x8000_0002..=0x8000_0004;

pub fn cpu_id() -> CpuId {
    let leaf0 = __cpuid(0);
    let vendor = bytes(&[leaf0.ebx, leaf0.edx, leaf0.ecx]);
    let brand = if __cpuid(0x8000_0000).eax >= *BRAND_LEAVES.end() {
        let registers: Vec<u32> = BRAND_LEAVES
            .map(__cpuid)
            .flat_map(|CpuidResult { eax, ebx, ecx, edx }| [eax, ebx, ecx, edx])
            .collect();
        bytes(&registers)
    } else {
        String::new()
    };
    CpuId {
        vendor,
        brand,
        signature: __cpuid(1).eax,
    }
}

/// ASCII packed four bytes to a register, low byte first, null-padded.
fn bytes(registers: &[u32]) -> String {
    let bytes: Vec<u8> = registers.iter().flat_map(|r| r.to_le_bytes()).collect();
    String::from_utf8_lossy(&bytes)
        .trim_end_matches('\0')
        .to_string()
}

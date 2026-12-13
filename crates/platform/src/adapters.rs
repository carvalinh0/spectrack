//! Windows names each GPU in its performance counters by the adapter's
//! LUID; NVML names it by PCI address. The kernel graphics interface links
//! the two from the list of adapters, without opening a device.

use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTERADDRESS, D3DKMT_ADAPTERINFO, D3DKMT_CLOSEADAPTER, D3DKMT_ENUMADAPTERS2,
    D3DKMT_QUERYADAPTERINFO, D3DKMTCloseAdapter, D3DKMTEnumAdapters2, D3DKMTQueryAdapterInfo,
    KMTQAITYPE_ADAPTERADDRESS,
};

/// Each adapter's `(bus, device)` PCI address with its LUID as counter
/// instances spell it, `0x00000000_0x0000D1E5`. Software adapters have no
/// PCI address and are left out.
pub fn adapter_luids() -> Vec<((u32, u32), String)> {
    let mut list = D3DKMT_ENUMADAPTERS2::default();
    // SAFETY: with no buffer the call only reports how many adapters exist.
    if unsafe { D3DKMTEnumAdapters2(&mut list) } < 0 {
        return Vec::new();
    }
    let mut adapters = vec![D3DKMT_ADAPTERINFO::default(); list.NumAdapters as usize];
    list.pAdapters = adapters.as_mut_ptr();
    // SAFETY: `adapters` holds `NumAdapters` entries and outlives the call.
    // An adapter added in between makes it fail, and the list stays empty.
    if unsafe { D3DKMTEnumAdapters2(&mut list) } < 0 {
        return Vec::new();
    }
    adapters.truncate(list.NumAdapters as usize);
    adapters
        .iter()
        .filter_map(|adapter| {
            let address = pci_address(adapter.hAdapter);
            // SAFETY: the handle was opened by the enumeration and is not
            // used after this.
            unsafe {
                D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
                    hAdapter: adapter.hAdapter,
                })
            };
            let luid = adapter.AdapterLuid;
            Some((
                address?,
                format!("0x{:08X}_0x{:08X}", luid.HighPart as u32, luid.LowPart),
            ))
        })
        .collect()
}

fn pci_address(adapter: u32) -> Option<(u32, u32)> {
    let mut address = D3DKMT_ADAPTERADDRESS::default();
    let mut query = D3DKMT_QUERYADAPTERINFO {
        hAdapter: adapter,
        Type: KMTQAITYPE_ADAPTERADDRESS,
        pPrivateDriverData: (&raw mut address).cast(),
        PrivateDriverDataSize: size_of::<D3DKMT_ADAPTERADDRESS>() as u32,
    };
    // SAFETY: `address` is the struct this query type fills and outlives
    // the call.
    (unsafe { D3DKMTQueryAdapterInfo(&mut query) } >= 0)
        .then_some((address.BusNumber, address.DeviceNumber))
}

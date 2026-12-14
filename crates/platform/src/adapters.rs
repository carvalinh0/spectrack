//! Windows names each GPU in its performance counters by the adapter's
//! LUID; NVML and IGCL name it by PCI address, ADLX by its PCI vendor and
//! device ids. The kernel graphics interface links them from the list of
//! adapters, without opening a device.

use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTERADDRESS, D3DKMT_ADAPTERINFO, D3DKMT_CLOSEADAPTER, D3DKMT_ENUMADAPTERS2,
    D3DKMT_QUERY_DEVICE_IDS, D3DKMT_QUERYADAPTERINFO, D3DKMTCloseAdapter, D3DKMTEnumAdapters2,
    D3DKMTQueryAdapterInfo, KMTQAITYPE_ADAPTERADDRESS, KMTQAITYPE_PHYSICALADAPTERDEVICEIDS,
    KMTQUERYADAPTERINFOTYPE,
};

pub struct Adapter {
    /// The `(bus, device)` part of the PCI address.
    pub address: (u32, u32),
    /// The PCI vendor and device ids.
    pub ids: Option<(u32, u32)>,
    /// As counter instances spell it, `0x00000000_0x0000D1E5`.
    pub luid: String,
}

/// Every adapter with a PCI address; software adapters have none and are
/// left out.
pub fn adapters() -> Vec<Adapter> {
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
            let mut address = D3DKMT_ADAPTERADDRESS::default();
            // SAFETY: each struct is the one its query type fills.
            let addressed =
                unsafe { query(adapter.hAdapter, KMTQAITYPE_ADAPTERADDRESS, &mut address) };
            let mut ids = D3DKMT_QUERY_DEVICE_IDS::default();
            // SAFETY: as above; physical adapter 0, the only one outside
            // linked-adapter setups.
            let identified = unsafe {
                query(
                    adapter.hAdapter,
                    KMTQAITYPE_PHYSICALADAPTERDEVICEIDS,
                    &mut ids,
                )
            };
            // SAFETY: the handle was opened by the enumeration and is not
            // used after this.
            unsafe {
                D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
                    hAdapter: adapter.hAdapter,
                })
            };
            let luid = adapter.AdapterLuid;
            addressed.then(|| Adapter {
                address: (address.BusNumber, address.DeviceNumber),
                ids: identified.then_some((ids.DeviceIds.VendorID, ids.DeviceIds.DeviceID)),
                luid: format!("0x{:08X}_0x{:08X}", luid.HighPart as u32, luid.LowPart),
            })
        })
        .collect()
}

/// Fills `data`; `false` when the adapter does not answer the query.
///
/// # Safety
/// `T` must be the struct the query type `kind` fills.
unsafe fn query<T>(adapter: u32, kind: KMTQUERYADAPTERINFOTYPE, data: &mut T) -> bool {
    let mut query = D3DKMT_QUERYADAPTERINFO {
        hAdapter: adapter,
        Type: kind,
        pPrivateDriverData: (data as *mut T).cast(),
        PrivateDriverDataSize: size_of::<T>() as u32,
    };
    // SAFETY: the caller vouches for `T`; `data` outlives the call.
    unsafe { D3DKMTQueryAdapterInfo(&mut query) >= 0 }
}

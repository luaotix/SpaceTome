//! Measure one interface. A tunnel can own the best IP route while the
//! underlying Wi-Fi adapter still carries every packet on the wire.
use super::Net;
use crate::config::Link;
use std::{mem::zeroed, ptr};
use windows_sys::Win32::{
    NetworkManagement::IpHelper::*,
    Networking::WinSock::{AF_INET, AF_UNSPEC},
};

fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())])
}
fn usable(r: &MIB_IF_ROW2) -> bool {
    r.OperStatus == 1 && r.Type != IF_TYPE_SOFTWARE_LOOPBACK
}
fn physical(r: &MIB_IF_ROW2) -> bool {
    // First two bits of InterfaceAndOperStatusFlags: HardwareInterface, FilterInterface.
    usable(r)
        && r.Type != IF_TYPE_TUNNEL
        && r.InterfaceAndOperStatusFlags._bitfield & 3 == 1
        && r.MediaConnectState != 2
}
fn interfaces<T>(f: impl FnOnce(&[MIB_IF_ROW2]) -> T) -> Option<T> {
    unsafe {
        let mut table = ptr::null_mut();
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return None;
        }
        let rows = std::slice::from_raw_parts(
            ptr::addr_of!((*table).Table).cast::<MIB_IF_ROW2>(),
            (*table).NumEntries as usize,
        );
        let value = f(rows);
        FreeMibTable(table.cast());
        Some(value)
    }
}

pub fn adapters() -> Vec<String> {
    // Explicit selection still supports TUN and virtual adapters, including
    // saved LUIDs. Hide duplicate filter layers from the list of new choices.
    interfaces(|rows| {
        rows.iter()
            .filter(|r| usable(r) && r.InterfaceAndOperStatusFlags._bitfield & 2 == 0)
            .map(|r| format!("{} | {}", unsafe { r.InterfaceLuid.Value }, text(&r.Alias)))
            .collect()
    })
    .unwrap_or_default()
}

type Cost = (u64, bool);
fn routes(links: &[&MIB_IF_ROW2]) -> Vec<(u32, Cost)> {
    let mut costs = Vec::new();
    unsafe {
        let mut table = ptr::null_mut();
        if GetIpForwardTable2(AF_UNSPEC, &mut table) != 0 || table.is_null() {
            return costs;
        }
        let entries = std::slice::from_raw_parts(
            ptr::addr_of!((*table).Table).cast::<MIB_IPFORWARD_ROW2>(),
            (*table).NumEntries as usize,
        );
        for row in entries {
            if row.DestinationPrefix.PrefixLength != 0
                || row.Loopback != 0
                || row.ValidLifetime == 0
                || !links
                    .iter()
                    .any(|r| r.InterfaceLuid.Value == row.InterfaceLuid.Value)
            {
                continue;
            }
            let mut ip: MIB_IPINTERFACE_ROW = zeroed();
            ip.Family = row.DestinationPrefix.Prefix.si_family;
            ip.InterfaceLuid = row.InterfaceLuid;
            if GetIpInterfaceEntry(&mut ip) == 0
                && ip.Connected != 0
                && ip.DisableDefaultRoutes == 0
            {
                costs.push((
                    row.InterfaceIndex,
                    (
                        u64::from(row.Metric) + u64::from(ip.Metric),
                        ip.Family != AF_INET,
                    ),
                ));
            }
        }
        FreeMibTable(table.cast());
    }
    costs
}

fn select<'a>(
    rows: &'a [MIB_IF_ROW2],
    last: Option<u64>,
    costs: impl FnOnce(&[&MIB_IF_ROW2]) -> Vec<(u32, Cost)>,
) -> Option<&'a MIB_IF_ROW2> {
    let links: Vec<_> = rows.iter().filter(|r| physical(r)).collect();
    // Avoid a route-table query on the common single-adapter path. This also
    // works on a LAN or when a VPN has removed all physical default routes.
    if links.len() <= 1 {
        return links.first().copied();
    }
    let routes = costs(&links);
    links.into_iter().min_by_key(|r| {
        let cost = routes
            .iter()
            .filter_map(|&(i, c)| (i == r.InterfaceIndex).then_some(c))
            .min()
            .unwrap_or((u64::MAX, true));
        (
            cost,
            Some(unsafe { r.InterfaceLuid.Value }) != last,
            std::cmp::Reverse(r.InOctets.saturating_add(r.OutOctets)),
            r.InterfaceIndex,
        )
    })
}
fn reading(r: &MIB_IF_ROW2) -> (Net, Link) {
    (
        Net {
            id: unsafe { r.InterfaceLuid.Value },
            tx: r.OutOctets,
            rx: r.InOctets,
        },
        Link {
            alias: text(&r.Alias),
            description: text(&r.Description),
        },
    )
}
// Only this positively identified TUN is shown as a reference. A VPN owning
// the default route is not, by itself, evidence of a particular proxy.
fn meta_tunnel(r: &MIB_IF_ROW2) -> bool {
    usable(r)
        && r.InterfaceAndOperStatusFlags._bitfield & 3 == 0
        && text(&r.Description).eq_ignore_ascii_case("Meta Tunnel")
}

#[derive(Default)]
pub(super) struct Reading {
    pub selected: Option<(Net, Link)>,
    pub tunnel: Option<Net>,
}

pub(super) fn read(adapter: &str, last: Option<u64>, track_apps: bool) -> Reading {
    interfaces(|rows| {
        let selected = if adapter.is_empty() {
            select(rows, last, routes)
        } else {
            adapter
                .split_once(" | ")
                .and_then(|(n, _)| n.parse::<u64>().ok())
                .filter(|&n| n != 0)
                .and_then(|id| {
                    rows.iter()
                        .find(|r| usable(r) && unsafe { r.InterfaceLuid.Value } == id)
                })
        };
        Reading {
            selected: selected.map(reading),
            tunnel: if track_apps {
                rows.iter().find(|r| meta_tunnel(r)).map(|r| reading(r).0)
            } else {
                None
            },
        }
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn card(i: u32, flags: u8) -> MIB_IF_ROW2 {
        let mut r: MIB_IF_ROW2 = unsafe { zeroed() };
        r.Type = 71;
        r.InterfaceIndex = i;
        r.InterfaceLuid.Value = u64::from(i);
        r.OperStatus = 1;
        r.InterfaceAndOperStatusFlags._bitfield = flags;
        r
    }
    #[test]
    fn tunnel_and_filter_cannot_win_even_with_higher_traffic() {
        let mut tunnel = card(14, 0);
        tunnel.InOctets = 13_000_000_000;
        let mut wifi = card(8, 5);
        wifi.InOctets = 2_800_000_000;
        let mut lan = card(11, 1);
        lan.OperStatus = 2;
        let mut loopback = card(1, 1);
        loopback.Type = IF_TYPE_SOFTWARE_LOOPBACK;
        let rows = [tunnel, card(25, 2), card(26, 3), lan, loopback, wifi];
        assert_eq!(
            select(&rows, Some(14), |_| panic!())
                .unwrap()
                .InterfaceIndex,
            8
        );
        assert!(select(&rows[..5], None, |_| panic!()).is_none());
    }
    #[test]
    fn use_default_route_cost_and_keep_an_equal_link() {
        let mut wifi = card(8, 5);
        wifi.InOctets = 1 << 38;
        let rows = [wifi, card(11, 1)];
        let choose = |last, entries| select(&rows, last, |_| entries).unwrap().InterfaceIndex;
        assert_eq!(
            choose(Some(8), vec![(11, (10, false)), (8, (35, false))]),
            11
        );
        assert_eq!(choose(Some(8), vec![(11, (8, true))]), 11);
        assert_eq!(
            choose(Some(11), vec![(11, (10, false)), (8, (10, false))]),
            11
        );
        assert_eq!(choose(None, vec![]), 8);
    }
    #[test]
    fn tunnel_reference_requires_a_known_virtual_interface() {
        let mut r = card(14, 0);
        let a: Vec<_> = "Test adapter".encode_utf16().collect();
        r.Alias[..a.len()].copy_from_slice(&a);
        assert!(!meta_tunnel(&r));
        let b: Vec<_> = "Meta Tunnel".encode_utf16().collect();
        r.Description[..b.len()].copy_from_slice(&b);
        assert!(meta_tunnel(&r) && !physical(&r));
        r.InterfaceAndOperStatusFlags._bitfield = 2;
        assert!(!meta_tunnel(&r));
    }
    #[test]
    #[ignore = "interactive host, read-only; logs only adapter indexes"]
    fn active_physical_link() {
        let current = read("", None, true);
        let (n, link) = current.selected.expect("active physical adapter");
        if let Some(reference) = current.tunnel {
            assert_ne!(n.id, reference.id);
            let manual = read(&format!("{} | Test adapter", reference.id), None, false);
            assert_eq!(manual.selected.unwrap().0.id, reference.id);
            assert!(manual.tunnel.is_none());
            println!("PASS independent TUN reference, manual selection and tracking off");
        }
        let index = interfaces(|rs| {
            rs.iter()
                .find(|r| physical(r) && unsafe { r.InterfaceLuid.Value } == n.id)
                .map(|r| r.InterfaceIndex)
        })
        .flatten()
        .unwrap();
        let manual = read(&format!("{} | {}", n.id, link.alias), None, false)
            .selected
            .unwrap()
            .0;
        assert_eq!(manual.id, n.id);
        println!("Selected physical interface index {index}");
    }
}

//! Native Windows Wi-Fi Direct advertiser. No legacy AP or hotspot.
use super::{Event, Ipv4Addr};
use std::{sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc}, thread, time::Duration};

pub(super) fn start(tx: mpsc::Sender<Event>, stop: Arc<AtomicBool>, targets: Arc<Mutex<Vec<Ipv4Addr>>>) {
    thread::spawn(move || {
        #[cfg(target_os="windows")]
        if let Err(e) = windows_impl::run(&tx, &stop, &targets) {
            let _ = tx.send(Event::Direct(format!("Direct error: {e}")));
        }
        #[cfg(not(target_os="windows"))]
        { let _ = (&stop, &targets); let _ = tx.send(Event::Direct("Direct requires Windows 10/11".into())); }
        if let Ok(mut v) = targets.lock() { v.clear(); }
        let _ = tx.send(Event::DirectEnded);
    });
}

#[cfg(target_os="windows")]
mod windows_impl {
    use super::*;
    use windows::{
        Devices::{Enumeration::DevicePairingResultStatus, WiFiDirect::*},
        Foundation::TypedEventHandler,
        Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
    };
    use std::ffi::c_void;

    #[link(name="user32")]
    extern "system" {
        fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, flags: u32) -> i32;
    }
    fn confirm(name: &str) -> bool {
        let safe: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
        let msg: Vec<u16> = format!("Allow Wi-Fi Direct pairing with {safe}? Only accept your own phone.").encode_utf16().chain(Some(0)).collect();
        let title: Vec<u16> = "YuuZCast Direct - confirm device".encode_utf16().chain(Some(0)).collect();
        // YES/NO, question icon, default NO, foreground. Never pair silently.
        unsafe { MessageBoxW(std::ptr::null_mut(), msg.as_ptr(), title.as_ptr(), 0x00010000 | 0x124) == 6 }
    }
    struct Apartment;
    impl Drop for Apartment { fn drop(&mut self) { unsafe { RoUninitialize(); } } }

    fn pair(request: &WiFiDirectConnectionRequest, stop: &AtomicBool) -> Result<Option<WiFiDirectDevice>, String> {
        let info = request.DeviceInformation().map_err(|e|e.to_string())?;
        let name = info.Name().map_err(|e|e.to_string())?.to_string_lossy();
        if !confirm(&name) || stop.load(Ordering::Relaxed) { return Ok(None); }
        let pairing = info.Pairing().map_err(|e|e.to_string())?;
        if !pairing.IsPaired().map_err(|e|e.to_string())? {
            // Basic OS pairing; Windows may surface an additional device/PIN prompt.
            let result = pairing.PairAsync().map_err(|e|e.to_string())?.get().map_err(|e|e.to_string())?;
            let result = result.Status().map_err(|e|e.to_string())?;
            if result != DevicePairingResultStatus::Paired && result != DevicePairingResultStatus::AlreadyPaired {
                return Err(format!("Windows pairing did not complete (code {})", result.0));
            }
        }
        if stop.load(Ordering::Relaxed) { return Ok(None); }
        let id = info.Id().map_err(|e|e.to_string())?;
        let device = WiFiDirectDevice::FromIdAsync(&id).map_err(|e|e.to_string())?.get().map_err(|e|e.to_string())?;
        Ok(Some(device))
    }

    pub(super) fn run(tx: &mpsc::Sender<Event>, stop: &AtomicBool, targets: &Mutex<Vec<Ipv4Addr>>) -> Result<(), String> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED).map_err(|e|e.to_string())?; }
        let _apartment = Apartment;
        let publisher = WiFiDirectAdvertisementPublisher::new().map_err(|e|e.to_string())?;
        let advertisement = publisher.Advertisement().map_err(|e|e.to_string())?;
        advertisement.SetListenStateDiscoverability(WiFiDirectAdvertisementListenStateDiscoverability::Normal).map_err(|e|e.to_string())?;
        advertisement.SetIsAutonomousGroupOwnerEnabled(true).map_err(|e|e.to_string())?;
        advertisement.LegacySettings().map_err(|e|e.to_string())?.SetIsEnabled(false).map_err(|e|e.to_string())?;
        let listener = WiFiDirectConnectionListener::new().map_err(|e|e.to_string())?;
        let (rq_tx, rq_rx) = mpsc::sync_channel::<WiFiDirectConnectionRequest>(1);
        let token = listener.ConnectionRequested(&TypedEventHandler::<WiFiDirectConnectionListener, WiFiDirectConnectionRequestedEventArgs>::new(move |_, args| {
            if let Some(args) = args {
                if let Ok(request) = args.GetConnectionRequest() {
                    if let Err(e) = rq_tx.try_send(request) {
                        let rejected = match e { mpsc::TrySendError::Full(r) | mpsc::TrySendError::Disconnected(r) => r };
                        let _ = rejected.Close();
                    }
                }
            }
            Ok(())
        })).map_err(|e|e.to_string())?;
        if let Err(e) = publisher.Start() {
            let _ = listener.RemoveConnectionRequested(token);
            return Err(e.to_string());
        }
        let _ = tx.send(Event::Direct("Direct starting; turn on Wi-Fi on both devices".into()));
        let mut device: Option<WiFiDirectDevice> = None;
        let mut seen_status = None;
        let mut had_endpoint = false;
        while !stop.load(Ordering::Relaxed) {
            if let Ok(s) = publisher.Status() {
                if seen_status != Some(s) {
                    seen_status = Some(s);
                    if s == WiFiDirectAdvertisementPublisherStatus::Started {
                        let _ = tx.send(Event::Direct("Direct ready: scan laptop from APK".into()));
                    } else if s == WiFiDirectAdvertisementPublisherStatus::Aborted {
                        let _ = tx.send(Event::Direct("Direct unavailable: use APK HP host mode, join DIRECT in Windows Wi-Fi, then select phone without F3".into()));
                        break;
                    }
                }
            }
            if let Ok(request) = rq_rx.recv_timeout(Duration::from_millis(300)) {
                if device.is_none() {
                    match pair(&request,stop) {
                        Ok(Some(d)) => { device=Some(d); had_endpoint=false; let _=tx.send(Event::Direct("Direct paired: start mirroring on phone".into())); },
                        Ok(None) => { let _=tx.send(Event::Direct("Direct pairing declined".into())); },
                        Err(e) => { let _=tx.send(Event::Direct(format!("Direct: {e}"))); }
                    }
                }
                let _ = request.Close();
            }
            if let Some(d) = device.as_ref() {
                if d.ConnectionStatus().ok() == Some(WiFiDirectConnectionStatus::Disconnected) && had_endpoint {
                    let _ = d.Close(); device=None; had_endpoint=false;
                    if let Ok(mut t)=targets.lock(){t.clear();}
                    let _ = tx.send(Event::Direct("Direct disconnected; scan again".into()));
                } else if let Ok(pairs) = d.GetConnectionEndpointPairs() {
                    let mut ips=Vec::new();
                    for i in 0..pairs.Size().unwrap_or(0) {
                        if let Ok(p)=pairs.GetAt(i) {
                            if let Ok(host)=p.RemoteHostName() {
                                if let Ok(name)=host.CanonicalName() {
                                    if let Ok(ip)=name.to_string_lossy().parse::<Ipv4Addr>() {
                                        if ip.is_private() && !ips.contains(&ip) { ips.push(ip); }
                                    }
                                }
                            }
                        }
                    }
                    if !ips.is_empty() && !had_endpoint {
                        had_endpoint=true;
                        let _=tx.send(Event::Direct("Direct linked: start APK capture, then click phone".into()));
                    }
                    if let Ok(mut t)=targets.lock(){*t=ips;}
                }
            }
        }
        let _ = listener.RemoveConnectionRequested(token);
        if let Some(d)=device { let _=d.Close(); }
        let _=publisher.Stop();
        Ok(())
    }
}

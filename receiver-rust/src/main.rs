#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use std::{collections::VecDeque, io::{self, Read, Write}, net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc}, thread, time::{Duration, Instant}};
use minifb::{Window, WindowOptions, ScaleMode, Key, KeyRepeat, MouseButton, MouseMode};
use font8x8::{UnicodeFonts, BASIC_FONTS};
use openh264::{decoder::Decoder, formats::YUVSource};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

mod direct;
const W:usize=720; const H:usize=470;
const PORT:u16=8765;
const MAX_PACKET:usize=8*1024*1024;
type Audio=Arc<Mutex<VecDeque<i16>>>;
type Latest=Arc<Mutex<Option<Frame>>>;
struct Frame { w:usize,h:usize,pixels:Vec<u32> }
#[derive(Clone)] struct Peer { ip:Ipv4Addr,name:String }
enum Event { Found(Peer), Status(String), Direct(String), DirectEnded, Done }

fn local_ip(ip:Ipv4Addr)->bool { let b=ip.octets(); ip.is_private()||(b[0]==100&&(64..=127).contains(&b[1])) }
fn packet_len(n:[u8;4])->io::Result<usize>{
 let n=u32::from_be_bytes(n) as usize;
 if (9..=MAX_PACKET).contains(&n){Ok(n)}else{Err(io::Error::new(io::ErrorKind::InvalidData,"Invalid packet size"))}
}
fn exact(s:&mut TcpStream, mut buf:&mut [u8], stop:&AtomicBool, timeout:Duration)->io::Result<()> {
 let start=Instant::now();
 while !buf.is_empty(){
  if stop.load(Ordering::Relaxed)||start.elapsed()>timeout{return Err(io::Error::new(io::ErrorKind::TimedOut,"Read timeout / disconnected"));}
  match s.read(buf){Ok(0)=>return Err(io::ErrorKind::UnexpectedEof.into()),Ok(n)=>{let tmp=buf;buf=&mut tmp[n..];},Err(e) if matches!(e.kind(),io::ErrorKind::WouldBlock|io::ErrorKind::TimedOut|io::ErrorKind::Interrupted)=>{},Err(e)=>return Err(e)}
 } Ok(())
}
fn discover(tx:mpsc::Sender<Event>,quit:Arc<AtomicBool>,targets:Arc<Mutex<Vec<Ipv4Addr>>>){
 thread::spawn(move||{
  let sock=match UdpSocket::bind("0.0.0.0:0"){Ok(s)=>s,Err(_)=>return};let _=sock.set_broadcast(true);let _=sock.set_read_timeout(Some(Duration::from_millis(200)));
  let mut next=Instant::now();let mut b=[0u8;256];
  while !quit.load(Ordering::Relaxed){
   if Instant::now()>=next{
    let _=sock.send_to(b"YUZCAST2?",(Ipv4Addr::BROADCAST,8766));
    if let Ok(interfaces)=if_addrs::get_if_addrs(){for item in interfaces {if let if_addrs::IfAddr::V4(v)=item.addr {if let Some(addr)=v.broadcast {if local_ip(v.ip){let _=sock.send_to(b"YUZCAST2?",(addr,8766));}}}}}
    if let Ok(ips)=targets.lock(){for &ip in ips.iter(){let _=sock.send_to(b"YUZCAST2?",(ip,8766));}}
    next=Instant::now()+Duration::from_secs(2);
   }
   if let Ok((n,SocketAddr::V4(a)))=sock.recv_from(&mut b){if local_ip(*a.ip())&&b[..n].starts_with(b"YUZCAST2!"){
    let name=String::from_utf8_lossy(&b[9..n]).chars().filter(|c|!c.is_control()).take(40).collect();
    let _=tx.send(Event::Found(Peer{ip:*a.ip(),name}));
   }}
  }
 });
}
fn audio_stream(q:Audio)->Result<cpal::Stream,String>{
 let dev=cpal::default_host().default_output_device().ok_or("No audio device")?;
 let mut supported=dev.supported_output_configs().map_err(|e|e.to_string())?;
 let c=supported.find(|c|c.channels()==2&&c.min_sample_rate().0<=48000&&c.max_sample_rate().0>=48000&&matches!(c.sample_format(),cpal::SampleFormat::F32|cpal::SampleFormat::I16|cpal::SampleFormat::U16)).ok_or("48 kHz stereo unavailable")?.with_sample_rate(cpal::SampleRate(48000));
 let cfg=c.config();
 let stream=match c.sample_format(){
  cpal::SampleFormat::F32=>dev.build_output_stream(&cfg,move |out:&mut [f32],_|{if let Ok(mut a)=q.try_lock(){for x in out{*x=a.pop_front().unwrap_or(0) as f32/32768.0}}else{out.fill(0.0)}},|_|{},None),
  cpal::SampleFormat::I16=>dev.build_output_stream(&cfg,move |out:&mut [i16],_|{if let Ok(mut a)=q.try_lock(){for x in out{*x=a.pop_front().unwrap_or(0)}}else{out.fill(0)}},|_|{},None),
  cpal::SampleFormat::U16=>dev.build_output_stream(&cfg,move |out:&mut [u16],_|{if let Ok(mut a)=q.try_lock(){for x in out{*x=(a.pop_front().unwrap_or(0) as i32+32768) as u16}}else{out.fill(32768)}},|_|{},None),
  _=>return Err("Unsupported audio format".into())
 }.map_err(|e|e.to_string())?;
 stream.play().map_err(|e|e.to_string())?;Ok(stream)
}
fn receive(ip:Ipv4Addr, stop:Arc<AtomicBool>, latest:Latest, audio:Audio, tx:mpsc::Sender<Event>){
 thread::spawn(move||{
 let mut token=[b'0';32];let mut paired=false;
 for attempt in 0..5 {
  if stop.load(Ordering::Relaxed){break}
  let _=tx.send(Event::Status(if attempt==0{"Connecting - approve on phone".into()}else{"Reconnecting...".into()}));
  let outcome=(||->Result<(),String>{
   let mut s=TcpStream::connect_timeout(&SocketAddr::from((ip,PORT)),Duration::from_secs(3)).map_err(|e|e.to_string())?;
   let _=s.set_nodelay(true);let _=s.set_read_timeout(Some(Duration::from_millis(400)));let _=s.set_write_timeout(Some(Duration::from_secs(3)));
   let mut hello=[0u8;36];hello[..4].copy_from_slice(b"YUZ2");hello[4..].copy_from_slice(&token);s.write_all(&hello).map_err(|e|e.to_string())?;
   let mut head=[0u8;4];exact(&mut s,&mut head,&stop,Duration::from_secs(40)).map_err(|e|e.to_string())?;
   if &head!=b"YUZ2"{return Err(if &head==b"DENY"{"Denied or approval expired".into()}else if &head==b"BUSY"{"Phone already connected".into()}else{"Protocol mismatch; use APK 4.6".into()});}
   exact(&mut s,&mut token,&stop,Duration::from_secs(4)).map_err(|e|e.to_string())?;paired=true;
   let mut d=Decoder::new().map_err(|e|e.to_string())?;
   let _=tx.send(Event::Status("Connected | Esc to disconnect".into()));
   let mut body=Vec::with_capacity(256*1024);let mut rgb=Vec::new();let mut spare=Vec::new();let mut waiting_key=true;let mut received=0u64;let mut errors=0u64;let mut displayed=0u64;let mut last_report=Instant::now();
   while !stop.load(Ordering::Relaxed){
    exact(&mut s,&mut head,&stop,Duration::from_secs(10)).map_err(|e|e.to_string())?;
    let n=packet_len(head).map_err(|e|e.to_string())?;body.resize(n,0);exact(&mut s,&mut body,&stop,Duration::from_secs(10)).map_err(|e|e.to_string())?;
    if last_report.elapsed()>Duration::from_secs(2)&&displayed==0{let _=tx.send(Event::Status(format!("Waiting video | packets {} | decode errors {}",received,errors)));last_report=Instant::now();} match body[0]{
     1|2=>{
      received+=1;if waiting_key&&body[0]!=1{continue}if body[0]==1{waiting_key=false;}
      match d.decode(&body[9..]){
       Ok(Some(y))=>{
        displayed+=1;let(w,h)=y.dimensions();if w==0||h==0||w>4096||h>4096||w*h>4096*2160{return Err("Unsupported resolution".into())}
        rgb.resize(w*h*3,0);y.write_rgb8(&mut rgb);
        spare.resize(w*h,0);for (p,c) in spare.iter_mut().zip(rgb.chunks_exact(3)){*p=((c[0] as u32)<<16)|((c[1] as u32)<<8)|(c[2] as u32);}
        if let Ok(mut slot)=latest.lock(){let old=slot.replace(Frame{w,h,pixels:std::mem::take(&mut spare)});if let Some(old)=old{spare=old.pixels;}}
       },
       Ok(None)=>{},
       Err(e)=>{errors+=1;if displayed==0&&errors%5==1{let _=tx.send(Event::Status(format!("H264 error {}: {}",errors,e)));}if errors%12==0{waiting_key=true;d=Decoder::new().map_err(|e|e.to_string())?;}}
      }
     },
     3=>{if let Ok(mut a)=audio.lock(){for c in body[9..].chunks_exact(2){a.push_back(i16::from_le_bytes([c[0],c[1]]));}let max=19200;while a.len()>max{a.pop_front();a.pop_front();}}},
     _=>{}
    }
   } Ok(())
  })();
  if let Err(e)=outcome{let _=tx.send(Event::Status(e));}
  if let Ok(mut a)=audio.lock(){a.clear();}
  if stop.load(Ordering::Relaxed){break} if !paired {break}
  for _ in 0..10{if stop.load(Ordering::Relaxed){break}thread::sleep(Duration::from_millis(100));}
 }
 let _=tx.send(Event::Done);
 });
}
fn rect(buf:&mut[u32],x:usize,y:usize,w:usize,h:usize,c:u32){for yy in y..(y+h).min(H){let start=yy*W+x.min(W);let end=yy*W+(x+w).min(W);buf[start..end].fill(c)}}
fn label(buf:&mut[u32],x:usize,y:usize,s:&str,scale:usize,c:u32){for (i,ch) in s.chars().enumerate(){let xx=x+i*8*scale;if xx+8*scale>W{break}if let Some(g)=BASIC_FONTS.get(ch){for (row,bits) in g.iter().enumerate(){for bit in 0..8{if bits&(1<<bit)!=0{rect(buf,xx+bit*scale,y+row*scale,scale,scale,c)}}}}}}

fn fit_video_size(w:usize,h:usize,max_w:usize,max_h:usize)->(usize,usize){
 if w==0||h==0||max_w==0||max_h==0{return (1,1)}
 let scale=1.0f64.min(max_w as f64/w as f64).min(max_h as f64/h as f64);
 (((w as f64*scale).floor() as usize).max(1),((h as f64*scale).floor() as usize).max(1))
}
#[cfg(target_os="windows")]
fn fit_window(win:&Window,w:usize,h:usize){
 use std::ffi::c_void;
 #[repr(C)] struct Rect{left:i32,top:i32,right:i32,bottom:i32}
 #[link(name="user32")] extern "system"{
  fn GetWindowRect(hwnd:*mut c_void,rect:*mut Rect)->i32;
  fn GetClientRect(hwnd:*mut c_void,rect:*mut Rect)->i32;
  fn SystemParametersInfoW(action:u32,param:u32,data:*mut c_void,flags:u32)->i32;
  fn SetWindowPos(hwnd:*mut c_void,after:*mut c_void,x:i32,y:i32,cx:i32,cy:i32,flags:u32)->i32;
 }
 unsafe {
  let hwnd=win.get_window_handle(); if hwnd.is_null(){return}
  let mut outer=Rect{left:0,top:0,right:0,bottom:0};
  let mut inner=Rect{left:0,top:0,right:0,bottom:0};
  let mut work=Rect{left:0,top:0,right:0,bottom:0};
  if GetWindowRect(hwnd,&mut outer)==0||GetClientRect(hwnd,&mut inner)==0||SystemParametersInfoW(0x0030,0,(&mut work as *mut Rect).cast(),0)==0{return}
  let border_w=((outer.right-outer.left)-(inner.right-inner.left)).max(0);
  let border_h=((outer.bottom-outer.top)-(inner.bottom-inner.top)).max(0);
  let avail_w=(work.right-work.left-border_w-12).max(1) as usize;
  let avail_h=(work.bottom-work.top-border_h-12).max(1) as usize;
  let (vw,vh)=fit_video_size(w,h,avail_w,avail_h);
  let ww=vw as i32+border_w;let wh=vh as i32+border_h;
  let x=work.left+(work.right-work.left-ww)/2;let y=work.top+(work.bottom-work.top-wh)/2;
  SetWindowPos(hwnd,std::ptr::null_mut(),x,y,ww,wh,0x0004|0x0010);
 }
}
#[cfg(not(target_os="windows"))]
fn fit_window(_win:&Window,_w:usize,_h:usize){}

fn main(){
 let mut win=match Window::new("YuuZCast Rust 4.8 Preview | Native",W,H,WindowOptions{resize:true,scale_mode:ScaleMode::AspectRatioStretch,..WindowOptions::default()}){Ok(w)=>w,Err(_)=>return};
 win.set_target_fps(60);
 let(tx,rx)=mpsc::channel();let quit=Arc::new(AtomicBool::new(false));let targets=Arc::new(Mutex::new(Vec::<Ipv4Addr>::new()));discover(tx.clone(),quit.clone(),targets.clone());
 let mut direct_stop:Option<Arc<AtomicBool>>=None;let mut direct_status=String::from("F3: laptop host | APK HP host: join DIRECT in Wi-Fi");
 let audio:Audio=Arc::new(Mutex::new(VecDeque::with_capacity(20000)));let stream=audio_stream(audio.clone()).ok();let latest:Latest=Arc::new(Mutex::new(None));
 let mut peers:Vec<(Peer,Instant)>=Vec::new();let mut input=String::new();let mut status=String::from("Searching for phones on local network...");
 let mut cancel:Option<Arc<AtomicBool>>=None;let mut buf=vec![0;W*H];let mut mouse_down=false;let mut frame:Option<Frame>=None;let mut selected:Option<Ipv4Addr>=None;let mut last_size=(0usize,0usize);let mut video_mode=false;let mut source_size=(0usize,0usize);
 while win.is_open(){
  for event in rx.try_iter(){match event{Event::Found(p)=>{if let Some(v)=peers.iter_mut().find(|v|v.0.ip==p.ip){*v=(p,Instant::now());}else if peers.len()<32{peers.push((p,Instant::now()));}},Event::Status(s)=>status=s,Event::Direct(s)=>direct_status=s,Event::DirectEnded=>{direct_stop=None;},Event::Done=>{cancel=None;frame=None;selected=None;if let Ok(mut f)=latest.lock(){*f=None;}}}}
  peers.retain(|p|p.1.elapsed()<Duration::from_secs(12));
  if win.is_key_pressed(Key::Escape,KeyRepeat::No){if let Some(c)=cancel.as_ref(){c.store(true,Ordering::Relaxed);status="Disconnecting...".into();frame=None;}else{break}}
  let click=win.get_mouse_down(MouseButton::Left);let pressed=click&&!mouse_down;mouse_down=click;let mouse=win.get_mouse_pos(MouseMode::Discard).map(|(x,y)|{let(a,b)=win.get_size();let scale=(a as f32/W as f32).min(b as f32/H as f32);let dx=(a as f32-W as f32*scale)/2.0;let dy=(b as f32-H as f32*scale)/2.0;((x-dx)/scale,(y-dy)/scale)});
  if cancel.is_none(){
   let direct_click=pressed&&mouse.is_some_and(|(x,y)|x>=530.0&&x<696.0&&y>=420.0&&y<459.0);
   if direct_click||win.is_key_pressed(Key::F3,KeyRepeat::No){
    if let Some(s)=direct_stop.as_ref(){s.store(true,Ordering::Relaxed);direct_status="Stopping Direct...".into();}
    else {let s=Arc::new(AtomicBool::new(false));direct_stop=Some(s.clone());direct_status="Starting Direct...".into();direct::start(tx.clone(),s,targets.clone());}
   }
   for key in win.get_keys_pressed(KeyRepeat::Yes){let c=match key{Key::Key0|Key::NumPad0=>'0',Key::Key1|Key::NumPad1=>'1',Key::Key2|Key::NumPad2=>'2',Key::Key3|Key::NumPad3=>'3',Key::Key4|Key::NumPad4=>'4',Key::Key5|Key::NumPad5=>'5',Key::Key6|Key::NumPad6=>'6',Key::Key7|Key::NumPad7=>'7',Key::Key8|Key::NumPad8=>'8',Key::Key9|Key::NumPad9=>'9',Key::Period|Key::NumPadDot=>'.',Key::Backspace=>{input.pop();continue},_=>continue};if input.len()<15{input.push(c)}}
   let mut connect=win.is_key_pressed(Key::Enter,KeyRepeat::No);
   if pressed{if let Some((x,y))=mouse{if x>=24.0&&x<696.0&&y>=132.0&&y<292.0{let idx=((y-132.0)/40.0) as usize;if let Some((p,_))=peers.get(idx){input=p.ip.to_string();connect=true;}}else if x>=530.0&&y>=322.0&&y<366.0{connect=true;}}}
   if connect {match input.parse::<Ipv4Addr>(){Ok(ip) if local_ip(ip)=>{let c=Arc::new(AtomicBool::new(false));cancel=Some(c.clone());selected=Some(ip);frame=None;receive(ip,c,latest.clone(),audio.clone(),tx.clone());},_=>status="Enter a valid private LAN / VPN IPv4 address".into()}}
  }
  let mut new_frame=false;if let Ok(mut f)=latest.try_lock(){if let Some(new)=f.take(){frame=Some(new);new_frame=true;}}
  if cancel.is_some()&&frame.is_some(){
   let f=frame.as_ref().unwrap();let source=(f.w,f.h);let refit=win.is_key_pressed(Key::F2,KeyRepeat::No);if !video_mode||source_size!=source||refit{fit_window(&win,f.w,f.h);source_size=source;video_mode=true;}let size=win.get_size();if last_size!=size{win.set_title(&format!("YuuZCast HD | source {}x{} | window {}x{} | F2 fit",f.w,f.h,size.0,size.1));}
   if new_frame||last_size!=size{last_size=size;if win.update_with_buffer(&f.pixels,f.w,f.h).is_err(){break}}else{win.update();}
   continue
  }
  if video_mode{fit_window(&win,W,H);}video_mode=false;last_size=(0,0);source_size=(0,0);buf.fill(0x11151a);rect(&mut buf,24,24,672,78,0x20262d);label(&mut buf,40,36,"YUUZCAST / RUST 4.8 PREVIEW",2,0xe8eef4);label(&mut buf,40,73,"NATIVE VIEWER  |  DIRECT / USB / LAN / VPN",1,0x9fb0bf);
  label(&mut buf,24,114,"AVAILABLE PHONES (CLICK TO CONNECT)",1,0x9fb0bf);
  for (i,(p,_)) in peers.iter().take(4).enumerate(){let y=132+i*40;rect(&mut buf,24,y,672,34,0x242d34);label(&mut buf,36,y+11,&format!("{}  -  {}",p.name,p.ip),1,0xdce8ef);}
  if peers.is_empty(){label(&mut buf,36,149,"No device? Join phone DIRECT Wi-Fi or enter phone IP.",1,0xa5b5c2);}
  label(&mut buf,24,305,"MANUAL IP (DIRECT / LAN / USB / VPN)",1,0x9fb0bf);
  rect(&mut buf,24,322,490,44,0x252c35);label(&mut buf,36,336,if input.is_empty(){"Type phone IP"}else{&input},2,0xe6edf4);rect(&mut buf,530,322,166,44,0x87d9bf);label(&mut buf,544,336,"CONNECT",2,0x142720);
  label(&mut buf,24,382,&status,1,0xe6edf4);label(&mut buf,24,402,if stream.is_some(){"Audio ready | USB requires tethering | Esc to stop"}else{"Audio output unavailable | USB requires tethering"},1,0x91a5b1);
  let direct_line:String=direct_status.chars().take(62).collect();label(&mut buf,24,427,&direct_line,1,0xaedccb);
  rect(&mut buf,530,420,166,39,0x263a36);label(&mut buf,544,433,if direct_stop.is_some(){"STOP F3"}else{"DIRECT F3"},1,0xd9f1e8);
  win.set_title("YuuZCast Rust 4.8 Preview | Native");if win.update_with_buffer(&buf,W,H).is_err(){break}
 }
 if let Some(s)=direct_stop{s.store(true,Ordering::Relaxed);}
 quit.store(true,Ordering::Relaxed);if let Some(c)=cancel{c.store(true,Ordering::Relaxed)}
}
#[cfg(test)] mod tests{use super::*;#[test]fn lengths(){assert_eq!(packet_len(9u32.to_be_bytes()).unwrap(),9);assert!(packet_len(8u32.to_be_bytes()).is_err());assert!(packet_len(u32::MAX.to_be_bytes()).is_err());}#[test]fn addresses(){assert!(local_ip("192.168.42.129".parse().unwrap()));assert!(local_ip("100.64.0.1".parse().unwrap()));assert!(!local_ip("8.8.8.8".parse().unwrap()));}}

#[cfg(test)] mod video_tests {use super::*;#[test]fn decode_baseline_picture(){let packet:[u8;67]=[0,0,0,1,103,66,192,10,220,71,176,17,0,0,3,0,1,0,0,3,0,60,143,18,39,128,0,0,0,1,104,206,15,44,128,0,0,1,101,136,132,4,188,70,40,0,10,139,199,0,1,40,216,224,0,47,173,39,39,39,93,117,215,93,117,215,128];let mut d=Decoder::new().unwrap();let y=d.decode(&packet).expect("H264 decode failed").expect("no picture from IDR");assert_eq!(y.dimensions(),(64,48));let mut rgb=vec![0u8;64*48*3];y.write_rgb8(&mut rgb);assert!(rgb[0]>rgb[1].saturating_add(80));}}

#[cfg(test)] mod fit_tests{use super::*;#[test] fn native_fit(){assert_eq!(fit_video_size(1280,720,1400,800),(1280,720));assert_eq!(fit_video_size(1920,1080,1280,720),(1280,720));assert_eq!(fit_video_size(720,1600,1300,640),(288,640));}}

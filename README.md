# YuuZCast 4.6 beta — Wi-Fi Direct

Experimental Android 10+ / Windows 10–11 Wi-Fi Direct mode. No router, hotspot or internet required during local streaming; both Wi-Fi adapters must support P2P and Wi-Fi radios must be enabled. Existing LAN / USB tethering / private VPN modes remain.

1. Turn Wi-Fi on at both ends; turn hotspot off.
2. Open Windows EXE and click DIRECT (F3).
3. Open Android APK, grant nearby device permission (location permission on older Android), scan and select your laptop. Confirm the Windows/Android system pairing requests. Some drivers may require an additional OS pairing PIN.
4. Once linked, press START MIRRORING, approve MediaProjection and select the phone in the EXE. Approve the viewer on the phone. No manual IP or YuuZCast PIN.
5. Esc to stop viewer; STOP on phone to end capture. PUTUS DIRECT / F3 to disconnect the link.

Use HD Detail 720p/30 for older i3 laptops. Wi-Fi Direct driver compatibility and real-device performance are unverified. APK debug signed for testing; signing key differences may require uninstalling old builds. LAN/VPN stream protocol is not end-to-end encrypted; use trusted networks. No silent capture.

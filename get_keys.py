"""
Get decryption keys for M6/Bedrock DRM-protected DASH streams.
"""
import sys
import requests
from pathlib import Path
from pywidevine.device import Device
from pywidevine.cdm import Cdm
from pywidevine.pssh import PSSH

WVD_PATH = Path(r"C:\Users\TSTAC\RustProjects\streampro\cdm_output\Google\sdk_gphone_x86_64\22592\2389962332\google_sdk_gphone_x86_64_16.0.0_6dd1cf65_22592_l3.wvd")
PSSH_B64 = "AAAAWnBzc2gAAAAA7e+LqXnWSs6jyCfc1R0h7QAAADoIARIQPnFdTTtUWrOoUfhoSFjipyIkZXlKaGMzTmxkRWxrSWpvaVkyeHBjRjh4TXpFNE9EVXlOQ0o5"
LICENSE_URL = "https://lic.drmtoday.com/license-proxy-widevine/cenc/"
AUTH_TOKEN = "eyJhbGciOiJIUzUxMiIsInR5cCI6IkpXVCJ9.eyJvcHREYXRhIjoie1wibWVyY2hhbnRcIjpcIm02XCIsXCJzZXNzaW9uSWRcIjpcIjZwbGF5XCIsXCJ1c2VySWRcIjpcIjM1YTgxMDYxYWJlOTQ3ZTY4ZGI0OThmYWIwOTgwNTBiXCJ9IiwiY3J0IjoiW3tcImFjY291bnRpbmdJZFwiOlwiXCIsXCJhc3NldElkXCI6XCJkYXNoY2VuY19NNlwiLFwib3BcIjp7XCJjb25maWdcIjp7XCJIRFwiOntcIlBsYXlSZWFkeVwiOntcImFuYWxvZ1ZpZGVvT1BMXCI6MTUwLFwiY29tcHJlc3NlZERpZ2l0YWxWaWRlb09QTFwiOjUwMCxcIm1pblNMXCI6MzAwMCxcInVuY29tcHJlc3NlZERpZ2l0YWxWaWRlb09QTFwiOjMwMH0sXCJXaWRldmluZU1cIjp7XCJtaW5TTFwiOjUsXCJyZXF1aXJlSERDUFwiOlwiSERDUF9WMVwifX0sXCJTRFwiOntcIlBsYXlSZWFkeVwiOntcImFuYWxvZ1ZpZGVvT1BMXCI6MTAwLFwiY29tcHJlc3NlZERpZ2l0YWxWaWRlb09QTFwiOjUwMCxcIm1pblNMXCI6MjAwMCxcInVuY29tcHJlc3NlZERpZ2l0YWxWaWRlb09QTFwiOjI1MH0sXCJXaWRldmluZU1cIjp7XCJtaW5TTFwiOjEsXCJyZXF1aXJlSERDUFwiOlwiSERDUF9OT05FXCJ9fSxcIlZJREVPX0FVRElPXCI6e1wiUGxheVJlYWR5XCI6e1wiYW5hbG9nVmlkZW9PUExcIjoxMDAsXCJjb21wcmVzc2VkRGlnaXRhbFZpZGVvT1BMXCI6NTAwLFwibWluU0xcIjoyMDAwLFwidW5jb21wcmVzc2VkRGlnaXRhbFZpZGVvT1BMXCI6MjUwfSxcIldpZGV2aW5lTVwiOntcIm1pblNMXCI6MSxcInJlcXVpcmVIRENQXCI6XCJIRENQX05PTkVcIn19fX0sXCJvdXRwdXRQcm90ZWN0aW9uXCI6e1wiYW5hbG9ndWVcIjpmYWxzZSxcImRpZ2l0YWxcIjpmYWxzZSxcImVuZm9yY2VcIjpmYWxzZX0sXCJwcm9maWxlXCI6e1widHlwZVwiOlwicHVyY2hhc2VcIn0sXCJzdG9yZUxpY2Vuc2VcIjp0cnVlfV0iLCJpYXQiOjE3ODQwNTcwODcsImp0aSI6ImZXNHF5eGg4YTY5cEZ4R204WEozM2c9PSJ9.wLPfEs4INhvazUX1cuxfkfubm3_AaEt0S_kIUTboXQ8MsvLNWTKBgfvg07wxjqItI4rhxi2qrcRZk_-ojjVZ1g"

print(f"Loading WVD: {WVD_PATH}")
if not WVD_PATH.exists():
    for f in Path(r"C:\Users\TSTAC\RustProjects\streampro\cdm_output").rglob("*.wvd"):
        print(f"  Found WVD: {f}")
        WVD_PATH = f
        break

device = Device.load(WVD_PATH)
print(f"Device: security_level={device.security_level}, system_id={device.system_id}")

pssh = PSSH(PSSH_B64)
print(f"PSSH key_ids: {pssh.key_ids}")

cdm = Cdm.from_device(device)
session_id = cdm.open()
print(f"Session: {session_id.hex()}")

challenge = cdm.get_license_challenge(session_id, pssh)
print(f"Challenge: {len(challenge)} bytes")

print(f"Requesting license from: {LICENSE_URL}")
headers = {
    "Content-Type": "application/octet-stream",
    "User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
    "Origin": "https://www.m6.fr",
    "Referer": "https://www.m6.fr/",
    "x-dt-auth-token": AUTH_TOKEN,
}

resp = requests.post(LICENSE_URL, data=challenge, headers=headers, timeout=30)
print(f"Response: HTTP {resp.status_code} ({len(resp.content)} bytes)")

if resp.status_code != 200:
    print(f"Error body (first 500): {resp.text[:500]}")
    sys.exit(1)

cdm.parse_license(session_id, resp.content)

keys = cdm.get_keys(session_id)
print(f"\n{'='*60}")
print("DECRYPTION KEYS:")
for key in keys:
    print(f"  {key.kid.hex()}:{key.key.hex()}  ({key.type})")
print(f"{'='*60}")

with open("video_keys.txt", "w") as f:
    for key in keys:
        f.write(f"{key.kid.hex()}:{key.key.hex()}\n")
print("Keys saved to video_keys.txt")

cdm.close(session_id)
print("Done!")

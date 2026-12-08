#!/usr/bin/env python3
"""Daemon-side media catalogs and selected HLS download, using loopback only."""

import http.server
import json
import os
from pathlib import Path
import pty
import signal
import socket
import sqlite3
import struct
import subprocess
import sys
import tempfile
import threading
import time

REQUESTS = []
LOW = b"not-a-real-ts-low-quality" * 512
HIGH = b"not-a-real-ts-high-quality" * 512
MASTER = b"""#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=1000,RESOLUTION=640x360,CODECS=\"avc1.42e01e\"
/low.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2000,RESOLUTION=1280x720,CODECS=\"avc1.4d401f\"
/high.m3u8
"""
LOW_PLAYLIST = b"""#EXTM3U
#EXT-X-VERSION:3
#EXT-X-TARGETDURATION:2
#EXT-X-MEDIA-SEQUENCE:0
#EXTINF:1.0,
/low.ts
#EXT-X-ENDLIST
"""
HIGH_PLAYLIST = LOW_PLAYLIST.replace(b"/low.ts", b"/high.ts")
MPD = b"""<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" type=\"static\" mediaPresentationDuration=\"PT2S\">
 <Period><AdaptationSet contentType=\"video\" mimeType=\"video/mp4\">
  <Representation id=\"low\" bandwidth=\"1000\" width=\"640\" height=\"360\" codecs=\"avc1.42e01e\">
   <SegmentTemplate timescale=\"1\" duration=\"1\" initialization=\"/low-init.mp4\" media=\"/low-$Number$.m4s\"/>
  </Representation>
  <Representation id=\"high\" bandwidth=\"2000\" width=\"1280\" height=\"720\" codecs=\"avc1.4d401f\">
   <SegmentTemplate timescale=\"1\" duration=\"1\" initialization=\"/high-init.mp4\" media=\"/high-$Number$.m4s\"/>
  </Representation>
 </AdaptationSet><AdaptationSet contentType=\"audio\" mimeType=\"audio/mp4\" lang=\"en\">
  <Representation id=\"audio\" bandwidth=\"128000\" codecs=\"mp4a.40.2\">
   <SegmentTemplate timescale=\"1\" duration=\"1\" initialization=\"/audio-init.mp4\" media=\"/audio-$Number$.m4s\"/>
  </Representation>
 </AdaptationSet></Period>
</MPD>
"""


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_args):
        pass

    def payload(self):
        path = self.path.split("?", 1)[0]
        return {
            "/master.m3u8": MASTER,
            "/low.m3u8": LOW_PLAYLIST,
            "/high.m3u8": HIGH_PLAYLIST,
            "/low.ts": LOW,
            "/high.ts": HIGH,
            "/manifest.mpd": MPD,
        }.get(path)

    def do_HEAD(self):
        data = self.payload()
        if data is None:
            self.send_response(404)
            self.end_headers()
            return
        self.send_response(200)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Accept-Ranges", "bytes")
        self.end_headers()

    def do_GET(self):
        data = self.payload()
        if data is None:
            self.send_response(404)
            self.end_headers()
            return
        REQUESTS.append(self.path)
        start, end = 0, len(data) - 1
        requested = self.headers.get("Range")
        if requested and requested.startswith("bytes="):
            bounds = requested[6:].split("-", 1)
            start = int(bounds[0])
            if bounds[1]:
                end = min(int(bounds[1]), end)
            self.send_response(206)
            self.send_header("Content-Range", f"bytes {start}-{end}/{len(data)}")
        else:
            self.send_response(200)
        payload = data[start:end + 1]
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Accept-Ranges", "bytes")
        self.end_headers()
        self.wfile.write(payload)


def exact(peer, length):
    data = b""
    while len(data) < length:
        chunk = peer.recv(length - len(data))
        assert chunk, "unexpected IPC EOF"
        data += chunk
    return data


def request(peer, kind, payload):
    peer.sendall(struct.pack("=II", len(payload), kind) + payload)


def offer(peer, url, request_id, cookie):
    payload = json.dumps({"request_id": request_id, "url": url,
                          "filename": request_id + ".m3u8", "kind": "hls" if url.endswith("m3u8") else "dash",
                          "cookie": cookie, "selection": {"video": "", "audio": "", "subtitle": ""}}).encode()
    request(peer, 80, payload)
    raw = exact(peer, 4888)
    offer_id = struct.unpack_from("=I", raw, 0)[0]
    assert offer_id, raw[:32]
    return offer_id


def media_info(peer, offer_id):
    request(peer, 79, struct.pack("=I", offer_id))
    length = struct.unpack("=I", exact(peer, 4))[0]
    assert 0 < length <= 32768
    return json.loads(exact(peer, length))


def main(cdm):
    with tempfile.TemporaryDirectory(prefix="cdm-media-selection-") as root:
        root_path = Path(root)
        runtime = root_path / "runtime"
        runtime.mkdir(mode=0o700)
        environment = os.environ.copy()
        environment.update({"HOME": root, "XDG_RUNTIME_DIR": str(runtime),
                            "DOWNLOADMGR_ROOT": root})
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        master, slave = pty.openpty()
        daemon = subprocess.Popen([cdm, "daemon"], stdin=slave,
                                  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                  env=environment)
        os.close(slave)
        try:
            deadline = time.monotonic() + 10
            while not (runtime / "cdm.sock").exists() and time.monotonic() < deadline:
                assert daemon.poll() is None, "daemon exited"
                time.sleep(0.05)
            base = f"http://127.0.0.1:{server.server_port}"
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as peer:
                peer.settimeout(15)
                peer.connect(str(runtime / "cdm.sock"))
                offer_id = offer(peer, base + "/master.m3u8", "selected-low", "secret-cookie-value")
                info = media_info(peer, offer_id)
                assert info["status"] == "ready", info
                assert len(info["variants"]) == 2, info
                assert info["variants"][0]["height"] == 360, info
                encoded = json.dumps(info)
                assert "low.m3u8" not in encoded and "secret-cookie-value" not in encoded
                assert all("url" not in track and "uri" not in track
                           for group in ("variants", "audio", "subtitles")
                           for track in info[group]), info
                destination = root_path / "selected-low.ts"
                confirmation = json.dumps({"offer_id": offer_id, "dest_path": str(destination),
                    "selection": {"video": "v0.1000", "audio": "", "subtitle": ""}}).encode()
                request(peer, 81, confirmation)
                result, download_id = struct.unpack("=II", exact(peer, 8))
                assert result == 0 and download_id, (result, download_id)
            deadline = time.monotonic() + 15
            status = None
            while time.monotonic() < deadline:
                with sqlite3.connect(root_path / ".local/share/cdm/downloads.db") as db:
                    row = db.execute("SELECT status,cookie FROM downloads WHERE id=?",
                                     (download_id,)).fetchone()
                    status = row[0] if row else None
                    assert row[1] == "", row
                if status in ("DONE", "ERROR", "CANCELED"):
                    break
                time.sleep(0.1)
            assert status == "DONE", status
            assert destination.read_bytes() == LOW
            assert "/low.m3u8" in REQUESTS and "/low.ts" in REQUESTS, REQUESTS
            assert "/high.m3u8" not in REQUESTS and "/high.ts" not in REQUESTS, REQUESTS

            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as peer:
                peer.settimeout(15)
                peer.connect(str(runtime / "cdm.sock"))
                offer_id = offer(peer, base + "/manifest.mpd", "dash-info", "another-secret")
                info = media_info(peer, offer_id)
                assert info["status"] == "ready", info
                assert len(info["variants"]) == 2 and len(info["audio"]) == 1, info
                assert info["audio"][0]["supported"] is True, info
                assert all(track["supported"] for track in info["variants"])
                assert "high-$Number$.m4s" not in json.dumps(info)
                assert "another-secret" not in json.dumps(info)
        finally:
            daemon.send_signal(signal.SIGTERM)
            try:
                daemon.wait(timeout=3)
            except subprocess.TimeoutExpired:
                daemon.kill()
                daemon.wait(timeout=3)
            os.close(master)
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    main(sys.argv[1])

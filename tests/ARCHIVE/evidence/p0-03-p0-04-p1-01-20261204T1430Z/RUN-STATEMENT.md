# P0-03 / P0-04 / P1-01 continued observations — 2026-12-04

- recorded_at: 2026-12-04T14:30:00Z (22:30 +08)
- evidence_valid_for_pass: false
- gate_impact: none; G4/R-02/six-field/K-03/K-08 unchanged. No pass claim, no reachability/success rate, no public-network extrapolation.

## P0-03 real server callback

1. Copy local `target/debug/coldrevive-ed2k.exe` (sha256 `189bca0763e280d2b733141b78b3c268726c8b8a69d58eda41ae7b859c16b11b`) to 209.
2. From 209, log in to `85.121.5.137:4232` with the eMule userhash read from `preferences.dat` first 16 bytes (`146fbd361f350e5d431b33fa7b55f46f`) and TCP port `31969`: high ID `0x043c0570`; after `0x1C` only `0x34/0x38`, `connection_hint=null`.
3. From 210, run `.run/p0_03_server_callback_capture.py`: real server login with the same userhash and advertised TCP port `47875`; assigned LowID `0x001eb920`; no UDP callback frame captured in 5 s; TCP responses again only `0x34/0x38`.

Boundary: real-server `0x35/0x36` remains unobserved. No callback success claim.

## P0-04 secure-ident → credit persistence

1. Extend `compat secure-ident-live emule-probe` with optional `--request-file`: after local verification of eMule's `0x85/0x86`, send `OP_STARTUPLOADREQ(0x48)` and record post-request opcodes only.
2. Against 209 eMule with fresh userhash `c0ffee…abcc` / `…abcd` and shared-file hash `91293ba78c8f6479bb1c90b3b57d2ed6`: `peer_signature_verified=true`, `file_request_sent=true`; eMule replied `0x55 len=0` then timed out; no file part or queue-rank frame.
3. 209 eMule was gracefully closed via PsExec in interactive session 2 (`CloseMainWindow=True`, `EMULE_EXITED`) and restarted via scheduled task `ColdRevive-Emule-Restart` (8.3 path `C:\PROGRA~2\eMule\emule.exe`).
4. `clients.met` before and after graceful close is byte-identical in the relevant sense (both 281321 B) and contains neither probe userhash. eMule logs live under `C:\Program Files (x86)\eMule\logs\` (not `config\logs`); they show startup lines only, no secure-ident/credit entry.

Boundary: eMule-side credit persistence remains unproven. The `0x55` frame is recorded as an observation, not interpreted as acceptance.

## P1-01 GUI reverse browse

1. Downloaded eMule 0.60d source archive from the pinned community release and confirmed `MP_SHOWLIST=10106` (`srchybrid/MenuCmds.h`) and `IDS_VIEWFILES="&View Shared Files"`; list control is `IDC_CLIENTLIST=2630`.
2. Wrote a Win32 helper that allocates an `LVITEM` in the eMule process, selects row 0 of the client list, and sends `WM_COMMAND/MP_SHOWLIST` to the list window. The helper reported `BROWSE_SENT=1|TARGET=0`.
3. Orchestrated a local `serve --shared-browse everybody` on port 4662 plus an eMule client connection, then triggered the GUI menu command. The eMule side closed the probe connection (`os error 10054`) before `HELLOANSWER`; no `0x4A/0x5D/0x5E` frame and no serve browse counter were observed.

Boundary: GUI-initiated reverse browse remains unclosed. We proved the menu command can be sent programmatically, but did not observe eMule generating the browse request on a live connection.

## Files

See `MANIFEST.json` for sizes and sha256 values.

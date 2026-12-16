# Sources: every link used (2026-12-14 to 2026-12-16)

✅ read in full · 🟡 partly read or truncated · ❌ failed (with reason) · ⏭ linked but not yet read (follow-ups)

## OpenAI (official)
- ✅ Meet Skydive (launch post, 2026-12-14): https://openai.com/index/meet-skydive/
- ✅ Learn docs: https://learn.chatgpt.com/docs/features/skydive.md
- ✅ Help Center 20001745: https://help.openai.com/en/articles/20001745
- 🟡 Safety appendix (GPT-6.1 Terra system card; second half only seen as a summary): https://deploymentsafety.openai.com/gpt-6-1-terra/skydive
- ⏭ Introducing GPT-6.1 Terra: https://openai.com/index/introducing-gpt-6-1-terra
- ⏭ Auto-review: https://alignment.openai.com/auto-review/
- ⏭ ExploitGym paper: https://arxiv.org/abs/2605.11086
- OpenAI on X: https://x.com/OpenAI/status/2132557293476823050 · https://x.com/OpenAI/status/2132557295125139942
- Related (Dots agent): https://openai.com/index/introducing-dots/

## Press and analysis
- ✅ VentureBeat: https://venturebeat.com/orchestration/openai-unveils-skydive-a-persistent-audio-visual-agent-that-controls-your-entire-computer-by-voice-in-near-realtime
- ✅ Engadget: https://www.engadget.com/2345641/chatgpt-can-now-use-your-computer-while-you-tell-it-what-to-do/
- ✅ 36Kr / QbitAI, "Skydive reverse-engineered post-launch": https://eu.36kr.com/en/p/4114212328785665
- MacRumors: https://www.macrumors.com/2026/12/14/openai-skydive-real-time-mac-control/
- 9to5Mac: https://9to5mac.com/2026/12/14/openai-launches-skydive-a-new-way-to-control-your-mac-by-voice-with-chatgpt/
- The National: https://www.thenationalnews.com/future/technology/2026/12/15/openai-launches-skydive-as-fastest-way-for-ai-to-operate-a-computer/
- Yahoo Tech: https://tech.yahoo.com/ai/chatgpt/articles/openai-launches-skydive-letting-chatgpt-203602960.html
- adigitalboom explainer: https://adigitalboom.com/tech/chatgpt-skydive/
- ❌ TechFlow, "From GPT-6.3 Astra to Skydive" (HTTP 403): https://techflowpost.com/en-US/article/36211/openai-astra-skydive-slow-fast
- Cited by the Antigravity report, not read by us: macstories.net, every.to, developersdigest.tech, flaviocopes.com

## Social posts (reverse-engineering origin stories)
- Walid ("used Skydive to reverse engineer Skydive… Freefall"): https://x.com/WalidBou07/status/2132636600739778992 (❌ HTTP 402)
- Sergi ("Skydive to reverse engineer Skydive"): https://x.com/Sergimcc/status/2132740046562185555
- Charly Wargnier on Freefall: https://x.com/DataChaz/status/2132753969231573114
- X trending, "Freefall in 30 minutes": https://x.com/i/trending/2132807745619575055

## Open-source projects (repo, then files we read)
1. walidboulanouar/freefall: https://github.com/walidboulanouar/freefall
   - ✅ https://raw.githubusercontent.com/walidboulanouar/freefall/main/README.md
   - ✅ site https://walidboulanouar.github.io/freefall/
   - ⏭ BENCHMARKS.md, SECURITY.md, CONTRIBUTING.md, docs/llms.txt, docs/what-leaves-your-computer/, docs/freefall-vs-openai-skydive/, docs/openai-skydive-alternative-windows/, src/freefall/*, app/*
2. wr-web/openskydive: https://github.com/wr-web/openskydive
   - ✅ docs/REVERSE_ENGINEERING.md: https://raw.githubusercontent.com/wr-web/openskydive/main/docs/REVERSE_ENGINEERING.md
   - ✅ docs/ARCHITECTURE.md: https://raw.githubusercontent.com/wr-web/openskydive/main/docs/ARCHITECTURE.md
   - ✅ docs/OMNI_TRAINING.md: https://raw.githubusercontent.com/wr-web/openskydive/main/docs/OMNI_TRAINING.md
   - ✅ docs/SAFETY.md: https://raw.githubusercontent.com/wr-web/openskydive/main/docs/SAFETY.md
   - ✅ commits: https://github.com/wr-web/openskydive/commits/main/
   - ⏭ QUICKSTART.md, docs/FULL_DUPLEX.md, docs/LATENCY_AND_TIERS.md, docs/QWEN_STREAM.md, docs/BASELINE_OPTIMIZATIONS.md, docs/DATASETS_AND_MODELS.md, docs/SYNTHETIC_UI_DATASET.md, docs/TRAINING_PLAN.md, docs/V3_EXPERIMENTS.md, openskydive/tiers.py, streaming.py, safety.py
   - Hugging Face adapter: https://huggingface.co/rui232/openskydive-omni-3b-lora-v2
3. colonelpanic8/freefall (unofficial Rust Skydive client): https://github.com/colonelpanic8/freefall
   - ✅ https://raw.githubusercontent.com/colonelpanic8/freefall/main/README.md
   - ✅ **docs/protocol.md**: https://raw.githubusercontent.com/colonelpanic8/freefall/main/docs/protocol.md
4. weishuyue/SkydiveKit (Rust + Tauri, Windows): https://github.com/weishuyue/SkydiveKit
   - ✅ docs/architecture.md: https://raw.githubusercontent.com/weishuyue/SkydiveKit/main/docs/architecture.md
   - ⏭ **src-tauri/src/desktop/win.rs, src-tauri/src/vision.rs, src-tauri/src/lib.rs**, docs/validation.md, docs/desktop-031.md, docs/voice-provenance.md
5. lymvista/DeskDive (Rust): https://github.com/lymvista/DeskDive
   - ⏭ skills/deskdive/SKILL.md, Windows source
6. Valen-Team/open-skydive: https://github.com/Valen-Team/open-skydive
   - ✅ README: https://raw.githubusercontent.com/Valen-Team/open-skydive/main/README.md
   - ✅ docs/observations.md: https://raw.githubusercontent.com/Valen-Team/open-skydive/main/docs/observations.md
   - ⏭ docs/mcp.md, docs/getting-started.md, docs/packaging.md, docs/performance.md, docs/testing.md
7. Abhishek764/opensky: https://github.com/Abhishek764/opensky
   - ✅ README: https://raw.githubusercontent.com/Abhishek764/opensky/main/README.md
   - ✅ docs/ARCHITECTURE.md: https://raw.githubusercontent.com/Abhishek764/opensky/main/docs/ARCHITECTURE.md
   - ⏭ **src/opensky/elements.py (UIA)**, screen.py, actions.py, safety.py, parakeet.py, voice.py, docs/SKYDIVE.md
8. saadkamal/opensky: https://github.com/saadkamal/opensky
   - ✅ README: https://raw.githubusercontent.com/saadkamal/opensky/main/README.md
   - ✅ docs/local.md: https://raw.githubusercontent.com/saadkamal/opensky/main/docs/local.md
   - ⏭ docs/commands.md, docs/latency.md, docs/linux.md, SECURITY.md, app/*
9. icodehq/icode-dive: https://github.com/icodehq/icode-dive
   - ✅ README: https://raw.githubusercontent.com/icodehq/icode-dive/master/README.md
   - ⏭ docs/architecture.md, docs/protocol.md
10. zicojiao/opendive: https://github.com/zicojiao/opendive
11. Steelman-Labs/open-skydive: https://github.com/Steelman-Labs/open-skydive
    - ⏭ Dexter-1 submodule, docs/
12. nafisfaysal/OpenSkydive: https://github.com/nafisfaysal/OpenSkydive
    - ✅ docs/ARCHITECTURE.md: https://raw.githubusercontent.com/nafisfaysal/OpenSkydive/main/docs/ARCHITECTURE.md
    - ⏭ TESTING.md, GUIDE.md, SECURITY.md, Latency.swift

- GitHub search (115 results, only page 1 read): https://github.com/search?q=skydive+openai&type=repositories ⏭ pages 2–12
- Models mentioned: `SteelmanLabs/Dexter-1-0.8B`, `omlab/VLX-Decide-1.0-2B`, `Qwen/Qwen2.5-Omni-3B`, `qwen3-vl:2b-instruct` / `qwen3-vl:4b` (Ollama), NVIDIA Parakeet TDT 0.6B v3
- Not relevant (name clash): https://github.com/skydive-project/skydive (network analyzer), https://alternativeto.net/software/skydive/

## YouTube
**Existence checked** via oEmbed (title and channel match): HchyMFXqvus, suIHOhNhgao, PTuBIC_1tmc, HyCI00V-rDA, xPQhHj4Gprw, Nhs6sTIxsb4, 2lDQHLyMngI, mbeRalPfjo8, wUT74oGkY9Y, js3HKz6-IBA, Skj8yOAGEPI, zXsRtO38XyM.

**Not checked:** video contents and view counts (watch pages can't be read by automated fetching).

The full catalog below comes from the Antigravity report (187 items). Only the 12 IDs above were checked.

### Official (@OpenAI)
- Introducing Skydive in ChatGPT (23:13): https://www.youtube.com/watch?v=suIHOhNhgao
- Meet Skydive in ChatGPT (2:20): https://www.youtube.com/watch?v=PTuBIC_1tmc
- Steve Way + Danny Kurtzman React to Skydive (accessibility): https://www.youtube.com/watch?v=HyCI00V-rDA
- GPT-6.1 Terra is now in orbit: https://www.youtube.com/watch?v=tTuk4pGnT0A

### Most useful for research (hands-on, limits, clones)
- Max Blade, pushed to the limits (built its own voice): https://www.youtube.com/watch?v=xPQhHj4Gprw · 4.5 h live: https://www.youtube.com/watch?v=NTsUfqDpF2A
- Alex Volkov, "It Cheated" (GeoGuessr; ElevenLabs voice): https://www.youtube.com/watch?v=Nhs6sTIxsb4 · watch party: https://www.youtube.com/watch?v=ersPgc1QeE8
- Peter Yang, games (StarCraft / Cyberpunk failure): https://www.youtube.com/watch?v=2lDQHLyMngI
- Matt Johnston, where fast computer use hits a reasoning wall: https://www.youtube.com/watch?v=HsvhH4tyEyQ
- Every, "So fast we asked it to slow down": https://www.youtube.com/watch?v=2YJkQ2wXHXE
- Developers Digest, in 7 minutes (quota math): https://www.youtube.com/watch?v=Skj8yOAGEPI
- KodeKloud, how AI computer use actually works: https://www.youtube.com/watch?v=aWAr232z0-g
- Cesar Zayas, Skydive vs Claude Code: https://www.youtube.com/watch?v=GFub9hY_0Uo
- Ishan Sharma (iPhone Mirroring, Blinkit): https://www.youtube.com/watch?v=ufDPeZyYPAo
- Arsh Goyal tutorial (Swiggy, Hindi): https://www.youtube.com/watch?v=cUJUVNi-yb8
- Varun Mayya live demo (Kannada): https://www.youtube.com/watch?v=nZ7w6HxRoNU
- Hector Garcia CPA, QuickBooks: https://www.youtube.com/watch?v=mbeRalPfjo8
- Edwin Chen, bookkeeping / ERP: https://www.youtube.com/watch?v=JuLqfVmiNWw
- Circuit Current, missing on Windows / usage: https://www.youtube.com/watch?v=59rl71TnagU
- Opaya, "$500 catch": https://www.youtube.com/watch?v=GjEs28he-vw
- Freefall Short (Presto): https://www.youtube.com/shorts/wUT74oGkY9Y
- OpenSky Short (Sparkedix): https://www.youtube.com/shorts/js3HKz6-IBA
- Skydive vs Google free Gemini Agent: https://www.youtube.com/watch?v=zXsRtO38XyM · https://www.youtube.com/shorts/w97N3kBFbvw
- Privacy: https://www.youtube.com/shorts/2XqCjFAB5Iw · https://www.youtube.com/shorts/o_3LWy9jvcY · https://www.youtube.com/shorts/bm8jhhuVsr8

### All long-form (from the Antigravity catalog)
HchyMFXqvus (Asmongold) · suIHOhNhgao · PTuBIC_1tmc · tTuk4pGnT0A · xEw_kd5bHgo (BetterWay) · XiEGjUuuzh8 (Brock Mesarich) · 2lDQHLyMngI · nZ7w6HxRoNU · xPQhHj4Gprw · UOQBHC4FTKg (ES) · u4itRRXmWsM (JTBC, KO) · 8_f1rlEDdZc (WorldofAI) · fcrek1lgrFI (TR) · NTsUfqDpF2A · HyCI00V-rDA · Xq9wCSB9Mf8 (Akshay Saini) · 2YJkQ2wXHXE · ku-poG2uOuQ (Rob Shocks) · SL9NDZG7K84 (Alex Finn) · ZuI45aYixOE · iEiXK67LE_0 · ikJ46Tmet1M (RU) · NrH3L3r-aTo (Ray Fernando) · UzjtndHScKc · 9Vebs9oBbqs (Wes Roth) · QHWIejVVk4I (Logic Pro) · tV4o_U_132I (JA) · Tma-E96vDJE · SSqJBjqbGHc (Bloomberg) · glwSOcDtMLM · ufDPeZyYPAo · T2iFLz6a1KA · Skj8yOAGEPI · ersPgc1QeE8 · 6JWOkBrsixM (HI) · AzxDdQzy6Ho (KO) · tPPYSOEPis4 (TH) · HsvhH4tyEyQ · B0ORCHd6VBM · T8HgD9tyoEQ (HI) · BVF1Wq_URYk · oEFYaSpTrNk (ZH) · z_NSw3aLWwk (Schwarzmüller) · GjEs28he-vw · eDxivJuAP6k (Nate Herk) · yxoQo1ZN6gI · fa1KxMB4LNA · u8V8nS4QzQs · 0OGJZxhyjK0 · 1XRvvljR56o · Nhs6sTIxsb4 · dRMOgEB-HiA · Pj1PSNQq6eg (Bloomberg) · SHD-oLTA5EY · 5n3HB6tuNHA (Web Dev Cody) · GFub9hY_0Uo · 89JLivIk7L0 · JPbP1Cq4r1A · cUJUVNi-yb8 · iFXfsDZ1Psk · zXsRtO38XyM · JuLqfVmiNWw · z5lxeAQq7UY · JFTf-vJZwiE · BHjPEOqyPh0 · SASMxpN51ek · VfKEyyoCMA4 · LQWBLzTVsOs · mbeRalPfjo8 · 2WDLQIZn4as · 7RamF-b56OY · aWAr232z0-g · 86evqEnOZKc · oVYmpYKPz2s · 2OIeY0T4Rrs (JA) · 9FVsNFxLh-E · VQ5JB1YHJiw · PMIqurhGkOI · rZwAcf0-q4c · fOp5dhU0GQg · qIpnoNSJ5ao · T6OQrc2aKzg (HI) · IZVWw7QO2hw (Cashify) · AiBNgGDXcJg · Dkt8OpijOXk · 59rl71TnagU · AqiF4SWw-E8

URL pattern: `https://www.youtube.com/watch?v=<ID>`

### All Shorts (from the Antigravity catalog)
KCHnhPfmR8c · w97N3kBFbvw · VeYQ17jqW_g · 8QidjWbdBzI (TE) · _jJoBAk9RHQ · rwkaP2wOoiU · SBOarpDAc9s · 4xjpASzjfIA · DBN73tZGga8 · 8EmRXRN22Lk · Eh_U8GVo_sI · 7tcr_YerLPo · LjaIRDcQb9k · CkeDGOkRFo0 · 813ovDmk_Is · wUT74oGkY9Y · KBLQ_0cYaUY · A3_4dg8_c4U · SJK328bVp-g · pLPcQA1rjh8 · RAyodOmcJ0I · mZELgMMp5Rk · waYJIs7-2p0 · WGINTCxZnmk · oBVM09f_Kcw · 9bGTTEGh6OU · js3HKz6-IBA · o_3LWy9jvcY · OUJpwPLPV2g · I02dt9mLSlI · Qdmf6WhEjCM · wiBvqRck3NI · WNOOb-hsmNE · dQ64B5xwj6U · X-BbuaXMLho · vsFkwPhzWeM · -iFR61x8EcI · FY67EvXS64c · si4lB36jYqU · tfWCrqYdKws · B44i1OAEakQ · 2lhlkRhb3HE · tiB6erkf0ck · si-Bs5YqD8k · x1-RpENPHpw · BlE-u-DAEQc · THp5e3okDkk · SOpxGGVA0h4 · 4v-Dqo1OWxw · 5jxgMOEWmU0 · 7L7L2haWIG4 · HflqQrd7KQk · Bg9eLEZABq4 · VvmC4llhMkA · Hus7FC3Mmy4 · Y61Z9qrnb1E · LqmolgKaJV0 · K7Z3_YK5B-4 · 6GeljMHe2EI · _rqNApaQw64 · Be5oLKdaWWc · F68vHKyady0 · Vj-Pb_ZdnpQ · Oke9fBzExJw · Yd8UbQmWKSc · KtdgzgLDkF8 · 4EKGS0VLUEk · BzhvHB6e-lI · 48VjdZLvSNU · L4_Lpf0EzEA · glUAvrVqdAY · BVxNnxrl614 · mxHKmiWnvf4 · xfJesXZsWIM · PTuybr5tR0M · bm8jhhuVsr8 · oiOXim2Xq7Y · h1lqVyclVPQ · 2c7ePabq3m4 · TZdAF9NdcUo · vFg6OFMpW2M · ugVlnxCvfZ8 · cx_JawppXEc (TA) · IkhrB-iWamU · pzi3c8fBVbo · M7vlJMYtnO8 · 2XqCjFAB5Iw · Brj4uTAZRmQ · 8qIVVy39E5g · 5Jp65mm6a28 (NDTV) · tz5OYjstfYQ · 8db6wMNtWWc · p3xEG8ykOoc · n2UOQv_iGNI · 7xYbArcdXds · 5YD1An4ZoLQ · EPamvXi2uEs · _K2sstYTDms · dxqnirKkmtQ · OYzd5uK-fsU (HI)

URL pattern: `https://www.youtube.com/shorts/<ID>`

## NEXUS internal references used
- `docs/testing/feature-ratings.md` (69 features, average 3.04, 2026-12-11)
- `AGENTS.md`; `docs/changes/240`–`248`; `docs/features/249-pause-only-when-the-owner-talks-plan.md`
- `src-tauri/src/ghost_center.rs`, `tts_voice_provider.rs`, `voice_catalog.rs`, `frontend/src/stage/annotations/drawKit.ts`
- Plan 199 (act while speaking) exists only as an untracked file in `D:\WINDOWS` (branch `feat/hand-mode-alignment`), **not on any remote**.

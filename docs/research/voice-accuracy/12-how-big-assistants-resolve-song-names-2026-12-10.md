# 12 — How Alexa, Siri, Google and others turn a spoken song name into the right song (2026-12-10)

Owner: "many open-source models and many might have already made this… how does Alexa, Siri, Google Assistant, Meta understand, so we can make it accordingly." Research from public papers and patents (sources at the end). Read together with the measured NEXUS baseline in [change 242](../../changes/242-song-matching-and-spotify-web-play.md).

## The common pattern

None of them trust one transcript. All of them do some mix of these five things.

| # | What they do | Who (public evidence) | NEXUS today |
|---|---|---|---|
| 1 | **Bias the recogniser with names the user is likely to say**, including pronunciations: the user's music library while a player is open, trending entities, local names | Google (contextual biasing; music library as bias list; on-device neural associative memory for rare names), Apple (forecast entity popularity → 20 % fewer errors on emerging names; region-specific language models) | Yes, partly: the owner's word list (played songs, Spotify library) goes into Whisper's prompt. Limited to ~600 characters, so it cannot hold a catalogue. |
| 2 | **Keep several hypotheses** (the recogniser's N-best list, or other readings) and choose later, against the catalogue | Amazon (N-best infused into entity retrieval, 750 h live traffic; patent: use other ASR hypotheses when the top one fails), Apple 2025 (phonetic search *beyond* the N-best, then rescoring: 4.4–7.6 % relative better on movie titles) | Only after a failure: the Hindi and Telugu re-readings run when nothing matched. Groq returns one hypothesis. |
| 3 | **Match by sound, not spelling**, against the catalogue; weight confusable sounds ("ban"/"van") above plain edit distance | Amazon (phonetic embeddings for entity resolution, Interspeech 2022; patent "language agnostic phonetic entity resolution" as a fallback when text matching fails) | Partly: `sound_match` on the titles Spotify shows, after 3 s; `fold_spelling` (this week) for romanised spellings. |
| 4 | **Use priors: popularity and the user's own history** | Amazon (dual encoder with listening preferences, +91 % on entity retrieval), Apple (popularity forecasting) | Partly: known names are preferred in the second chance; Spotify's own result order is the popularity prior. |
| 5 | **Retrieve candidates, then let a language model pick** | Apple 2024 (retrieval-augmented correction of rare music entity errors, no regression on the general benchmark) | No. |

**Hindi/English mixing specifically.** Google measured that most Indian-English entertainment queries contain Hindi song or film names and built an English recogniser with transliterated Hindi n-grams (69 % fewer Hindi word errors). Microsoft used Hindi song titles as *the* example of transliteration chaos in search ("Hindi song music is also one of the most searched items in India"). Both conclude the same as our measurement: one spelling does not exist, so matching must be spelling-tolerant and the recogniser must know the names.

**Meta:** no public paper on spoken song resolution was found; not claimed.

## Open source that can help

| Project | What it gives | Fit for NEXUS |
|---|---|---|
| OpenVoiceOS Common Play (OCP) | Tiered media intent matching; providers return results scored by fuzzy title similarity, threshold 50 | Same idea as ours; nothing better to copy. Its docs warn plain fuzzy matching does not scale to thousands of names. |
| AI4Bharat IndicXlit (`ai4bharat-transliteration`) | ~11 M-parameter transliteration model, Roman ↔ native script, 21 Indic languages incl. Hindi and Telugu | Could replace our rule-based `translit` for the second reading. **Licence unclear** (MIT on one PyPI page, CC BY-SA 4.0 on the GitHub page): check before use. Would add a model to the install. |
| Whisper / Groq (already used) | `language=hi` / `te` readings; prompt biasing | Already used; the measured weak spot is the English reading of Hindi names. |

## What this means for NEXUS, in order of measured impact

1. **Done this week (measured next):** "play" heard as "ple/plea", a pause after "play", the noise filter deleting those sentences, song rows over playlist cards, `-iya/-eya` spellings.
2. **Second opinion before pressing (pattern 2 + 3).** Run the Hindi and Telugu readings *in parallel with* the first Spotify search, not only after a failure (no added waiting; two more Groq calls). Score every title on Spotify's page against all three readings and press the one the readings agree on. This is the fix for "Hawayein → Hawaii", "Hasi → Haseen", "Galliyan → Ghaliya": the English reading names a real but wrong song, while the Hindi reading names the right one.
3. **Priors (pattern 4).** Prefer a title that is in the owner's word list or is Spotify's first song row; treat an English-dictionary title as suspicious when the request sounded Hindi.
4. **Language-model pick (pattern 5), optional.** Give the router the heard readings plus the titles on screen and ask which one; only when 2–3 disagree, to keep it fast and free.
5. **Bigger word list (pattern 1).** A seed list of the most-streamed Hindi/Telugu titles cannot fit in the prompt; it can be used on the *matching* side (pattern 3) instead.

## Sources

- Amazon: [Phonetic Embedding for ASR Robustness in Entity Resolution (Interspeech 2022)](https://www.isca-archive.org/interspeech_2022/zhou22h_interspeech.pdf); [Personalised entity retrieval with listening preferences (EMNLP 2023 industry)](https://aclanthology.org/2023.emnlp-industry.9.pdf); [N-best in entity retrieval (Interspeech 2021)](https://www.isca-archive.org/interspeech_2021/wang21b_interspeech.pdf); patents [US11157696](https://patents.google.com/patent/US11157696), [US12154558](https://patents.google.com/patent/US12154558), [US11817090](https://patents.google.com/patent/US11817090), [US9454957](https://patents.google.com/patent/US9454957).
- Google: [Contextual biasing (EP3966810)](https://patents.google.com/patent/EP3966810), [grapheme and phoneme biasing (US11217231)](https://patents.google.com/patent/US11217231), [on-device personalisation, arXiv 2110.02220](https://www.arxiv.org/pdf/2110.02220), [Deferred NAM, arXiv 2404.10180](https://arxiv.org/html/2404.10180v2), [biasing E2E models, arXiv 1906.09292](https://pdf.arxiv.org/pdf/1906.09292), [transliteration for code-switched ASR](https://research.google/pubs/transliteration-based-approaches-to-improve-code-switched-speech-recognition-performance/).
- Apple: [Retrieval-augmented correction of named-entity errors, arXiv 2409.06062](https://arxiv.org/html/2409.06062v1); [Phonetically-augmented rescoring, arXiv 2506.06117](https://arxiv.org/pdf/2506.06117); [Predicting entity popularity](https://machinelearning.apple.com/research/predicting-entity-popularity-to-improve-spoken-entity-recognition-by-virtual-assistants); [Server-side rescoring](https://machinelearning.apple.com/research/server-side-rescoring); [Regional language models](https://machinelearning.apple.com/2018/08/09/regionally-specific-language-models.html).
- India-specific: [English ASR with Hindi support, arXiv 2503.07522](https://arxiv.org/html/2503.07522v1); [Microsoft mixed-script IR, SIGIR 2014](https://microsoft.com/en-us/research/wp-content/uploads/2016/02/SIGIR_2014_MSIR.pdf); [two-stage transliteration, arXiv 2410.14709](https://arxiv.org/html/2410.14709v1).
- Open source: [OVOS OCP pipeline](https://openvoiceos.github.io/ovos-technical-manual/OCP_pipeline), [OCP skills](https://openvoiceos.github.io/ovos-technical-manual/OCP_skills); [AI4Bharat transliteration (PyPI)](https://pypi.org/project/ai4bharat-transliteration), [IndicNLP-Transliteration (GitHub)](https://github.com/AI4Bharat/IndicNLP-Transliteration).

Search results gave abstracts and excerpts; full papers were not read.

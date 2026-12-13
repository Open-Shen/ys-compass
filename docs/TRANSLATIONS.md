# Translation review

The 14 non-English locales are machine translations; every one needs native review. Per locale: keys whose translation is uncertain, and English source strings that look wrong or ambiguous.

## zh-cn

- installs.default_name: use the official name 原神 rather than "Genshin Impact"; confirm.
- region.cn: 官服 (vs B服) for the source's "Mainland China"; 国服 would also cover Bilibili, and 中国大陆 reads oddly beside B服. Confirm.
- home.banners, home.banner_name: 横幅 for launcher carousel images; 轮播图 is an alternative. Avoid confusion with wish banners (祈愿).
- launch_options.runner_label (and every "runner"): 运行器 has no established Chinese term for Wine/Proton runners.
- job.phase_validating vs job.phase_verifying: 正在检查文件 / 正在校验; source distinction between the two is unclear.
- Source: home.news vs home.posts_info: "News" heading over tabs including "Info" makes 新闻/资讯 close in meaning.
- game_settings.text_language, game_settings.voice_language: 文本语言/语音语言 should match the game's own settings menu; confirm against the client.
- mods.kind_chainload, mods.kind_companion: 链式加载 DLL / 伴随程序 are coined; no established Chinese terms for these mod kinds.
- network.playit_claim, network.state_claim: 认领 for "claim", 代理 for agent; 代理 also means proxy, which frp uses elsewhere ({proxy}).

## zh-tw

- installs.default_name: use the official name 原神 rather than "Genshin Impact"; confirm.
- region.cn: 國服 (what Taiwan players call the mainland server) for "Mainland China"; 陸服 is also common. region.bilibili B服 is the mainland nickname, may read oddly in Taiwan.
- add.region: "Region" rendered as 伺服器 (server), the game's own term in zh-tw, but it collides with the Open Shen "Server" page.
- launch_options.runner_label (and every "runner"): 執行器 has no established term for Wine/Proton runners.
- settings.data_folder: 資料目錄 chosen to avoid the awkward 資料資料夾.
- voice.*: 中文/英文/日文/韓文 assumed to match the zh-tw game's voice-language list; verify against the client.
- game_settings.text_language, game_settings.voice_language: 文字語言/語音語言 should match the game's own settings menu; confirm against the client.
- mods.kind_chainload, mods.kind_companion: 鏈式載入 DLL / 伴隨程式 are coined; no established terms.
- mods.patch: 用戶端修補程式 follows Microsoft zh-tw style; 客戶端補丁 is the more casual gaming wording.
- network.error_files and tunnel keys: "tunnel" rendered 通道; 隧道 is also common in Taiwan networking docs.
- network.playit_claim, network.state_claim: 認領 for "claim".

## fr-fr

Typography: U+00A0 (no-break space) before `:` `;` `?` `!` `%` and inside « », applied consistently. Units use French symbols: Go, Mo, Mo/s, ko/s. Decimal separator is `,`.

- home.preload / job.preload / job.error_no_preload: "Pré-installer" / "Pré-installation" follows the French Genshin launcher as best recalled; HoYoPlay may say "Pré-télécharger". Check against current HoYoPlay FR.
- add.voice_packs / home.voice_pack_unknown: "Packs de voix"; the game's own French term for voice-over packs is unverified (may be "Ressources vocales" or similar).
- region.cn / region.global: "Chine continentale" / "International"; the game has no official French names for these server groups. "Global" alone reads oddly as a French adjective without a noun.
- home.choose_runner and all `runner` keys: "runner" kept as an untranslated term (Lutris/Bottles usage); "exécuteur" sounds wrong to most users.
- job.cancelled: Collapse's "Annulé", a standalone status; notify.job_cancelled keeps its own agreement.
- notify.job_*: "{job} de {name} annulée/terminée" relies on every `job.*` noun being feminine (Installation, Mise à jour, Réparation, Pré-installation). A new masculine job name would break agreement.
- quit.keep: Collapse's "Non, annuler", answering the exit question with quit.confirm's "Oui".
- mods.kind_chainload: "DLL en chargement chaîné" is a coined calque of "chainload".
- mods.patch_on: "Chargé en mode {mode}" assumes {mode} is a `server_mode.*` label ("Serveur local", "Hébergé").

Source issues:
- settings.reduced_motion_description: "Off follows your system setting" is ambiguous (Off = when disabled? or "Off" is a value?). Translated as "when off, follows the system setting".
- home.social_link: "Social link" is vague; rendered "Réseau social".
- network.playit_claim, network.state_claim: "revendiquer" for playit's "claim"; "associer" may read more natural.
- network.frps_token: "Jeton" rather than "Token"; frp's docs and users mostly say "token".

## de-de

- format.percent: uses "{value} %" (DIN 5008 space); a no-break space would be better if the renderer wraps there.
- home.preload / job.preload: "Vorab-Download"; not verified against the current German Genshin/HoYoPlay wording.
- home.posts_notices: "Mitteilungen"; the German launcher's tab name may differ.
- settings.reduced_motion_description: source "Off follows your system setting" is ambiguous (does "Off" mean the toggle state?); rendered as "when off, the system setting applies".
- remove.kept_more.one: "1 weiteres Element" adds a noun since the kept items' gender is unknown.
- job.phase_*: infinitives ("Herunterladen") so they read in "{phase} {done} von {total} GB".
- mods.kind_chainload: "Chainload-DLL" keeps the English jargon; no common German term.
- network.playit_claim, network.state_claim: "beanspruchen" for playit's "claim"; "zuordnen" or "verknüpfen" may read more natural.
- network.method_upnp, network.error_upnp*: "Portweiterleitung" for port mapping; some routers say "Portfreigabe".

## es-es

- home.preload, job.preload, home.preload_offered, job.error_no_preload, job.error_update_first: "Preinstalar"/"Preinstalación" follows the EN launcher's "Pre-Install"; the official ES launcher term (possibly "Predescarga") is unconfirmed.
- Register: informal "tú" imperatives throughout, matching Genshin's ES text; switch to "usted" if a formal register is wanted.
- home.choose_runner, launch_options.runner_*, launch.*runner*: "runner" kept in English (Lutris/Heroic usage); "ejecutor" is the alternative.
- notify.job_done, notify.job_cancelled: "finalizada"/"cancelada" agree with the feminine job nouns (Instalación, Preinstalación, Reparación, Actualización); a new masculine job name would break agreement.
- job.cancelled: Collapse's "Cancelado", a standalone status, so it doesn't follow the feminine agreement above.
- region.cn: "China continental"; no official Spanish name for the server group is known.
- format.percent: "{value} %" with a space, per RAE; drop the space if the app prefers.
- Source, settings.reduced_motion_description: "Off follows your system setting" is ambiguous (does "Off" mean the toggle is off?); translated literally.
- mods.kind_chainload: "DLL de carga encadenada" is a coined calque.
- mods.ban_*: "banear"/"baneada" is gamer slang; "suspender" is the formal alternative.
- network.restart_needed: "anunciando" for "hands out" (the address given to clients); "facilitando" is an alternative.
- network.playit_claim, network.state_claim: "reclamar" for playit's "claim"; unverified against playit's own Spanish wording (if any).

## pt-pt

- Written in Brazilian Portuguese (pt-BR), as the app maps `pt-pt` to pt-BR; the file name may confuse European Portuguese reviewers. Collapse's strings come from its pt_BR.json, never pt_PT.json.
- Collapse's pt-BR calls the launcher "Cliente" (nav.launcher, nav.app_settings, settings.app_*); other strings keep "launcher".
- game_settings.fullscreen keeps "Tela cheia": Collapse's pt-BR says "Janela sem Borda" (borderless window), which is wrong here.
- job.cancelled: "Cancelado", a standalone status; the notify.job_* rewording above is unaffected.
- home.preload, job.preload, home.preload_offered, job.error_no_preload, job.error_update_first: "Pré-instalar"/"Pré-instalação" follows the EN launcher's "Pre-Install"; the official pt-BR launcher term is unconfirmed.
- notify.job_done, notify.job_cancelled, notify.job_failed: reworded as "Concluído: {job} de {name}." etc. because job nouns mix genders (Reparo is masculine, the rest feminine).
- home.choose_runner, launch_options.runner_*, launch.*runner*: "runner" kept in English; "executor" is the alternative.
- region.cn: "China continental"; no official pt-BR name for the server group is known.
- Source, settings.reduced_motion_description: "Off follows your system setting" is ambiguous; translated literally.
- mods.kind_chainload: "DLL de carregamento encadeado" is a coined calque.
- mods.ban_*: "banir"/"banida" is gamer usage; "suspender" is the formal alternative.
- Written in pt-BR like the rest of the file (baixar, arquivo, log).
- network.playit_claim, network.state_claim: "reivindicar" for playit's "claim"; "vincular" may read more natural.

## ru-ru

- notify.detected.other: restructured as "Добавлено установок, найденных на этом компьютере: {count}." so the genitive plural reads for 2-4 and 5+ alike (and for 21, 31…, which CLDR would put in `one`).
- notify.detected.one: "Добавлена 1 установка…" assumes the app uses `.one` only for exactly 1; Russian CLDR `one` also covers 21, 31, which would print "1" wrongly only if the app substitutes the literal.
- remove.kept_more.other: "и ещё {count}" has no counted noun, so it reads for any number.
- job.repair: "Восстановление"; the Russian launcher may use "Проверить файлы" or "Исправить".
- home.preload: "Предзагрузка" used as both button and job name.
- notify.job_*: wrapped as "Задача «{job}» для {name} …" because job nouns differ in gender (Установка f, Обновление n).
- runner: transliterated "раннер" (Lutris usage); may read as jargon.
- settings.reduced_motion_description: source "Off follows your system setting" is ambiguous; rendered as "when off, the system setting is used".
- mods.kind_chainload, mods.kind_companion: "DLL цепной загрузки" / "Сопутствующая программа" are coined; no established terms.
- network.playit_claim, network.state_claim: "привязать" for "claim" (bind the agent to the account), not a literal translation.
- network.log: "Журнал {tool}" puts the tool name in nominative after a noun; fine for Latin names, odd if {tool} ever becomes a Russian word.

## ja-jp

- installs.default_name: use the official name 原神 rather than "Genshin Impact"; confirm.
- add.region: rendered as サーバー (server), matching how the game's JP UI names Asia/America/Europe; "地域" would be a literal alternative.
- region.cn / region.global: 中国大陸 / グローバル are descriptive; no official JP launcher names for these exist.
- job.update: 更新 chosen over アップデート; HoYoPlay JP uses both in places.
- notify.job_cancelled / job_done / job_failed: `{job}` is a noun (インストール, 更新, 修復, 事前ダウンロード) inserted after の; reads fine for those four, would break if `{job}` ever holds a verb phrase.
- Source: home.offline says "Install and Update come back" without saying they are buttons; ambiguous in any language.
- game_settings.voice_language: ボイス言語 should match the game's own settings menu; confirm against the client.
- mods.kind_companion: 同時起動プログラム describes what it does rather than translating "companion"; mods.kind_chainload チェーンロード is a transliteration.
- network.playit_claim, network.state_claim: 登録 for "claim"; literal 申請/取得 read wrong, but 登録 loses the ownership nuance.
- network.error_upnp_not_public: "public" rendered as グローバルアドレス (the usual JP term) rather than 公開アドレス.

## ko-kr

- installs.default_name: use the official name 원신 rather than "Genshin Impact"; confirm.
- add.region: rendered as 서버 (server), as the game's KR UI does for Asia/America/Europe; 지역 would be a literal alternative.
- region.cn / region.global: 중국 본토 / 글로벌 are descriptive; no official KR launcher names exist.
- Particles after placeholders: used 은(는), 이(가), 을(를), (으)로 forms since the final consonant of `{path}`, `{name}`, `{version}` etc. is unknown at translation time; native review may prefer rephrasing to avoid them.
- notify.job_cancelled / job_done / job_failed: `{job}` assumed to be a noun (설치, 업데이트, 복구, 사전 다운로드).
- Source: home.offline says "Install and Update come back" without saying they are buttons; ambiguous in any language.
- mods.kind_chainload: 체인로드 is a transliteration; mods.kind_companion 동반 프로그램 is a literal calque.
- network.method_upnp and router keys: "router" rendered 공유기 (home-router term), not 라우터.
- network.playit_claim, network.state_claim: 등록 for "claim".

## th-th

Thai sentences end without a period (Thai convention); the source's sentence breaks become spaces.

- region.cn / region.global: "จีนแผ่นดินใหญ่" / "สากล"; Thai players often just say "CN" / "Global", unsure which the game's Thai UI uses.
- notify.job_cancelled / job_done / job_failed: `{job}` is a verb label ("ติดตั้ง", "อัปเดต"), so used "{job} {name}: ..." pattern; a native may prefer "การ{job}".
- home.choose_runner / launch_options.runner_label (and other "runner" keys): "รันเนอร์" transliteration; no established Thai term.
- add.voice_packs: "แพ็กเสียงพากย์"; the game's Thai wording for voice-over packs not confirmed.
- job.phase_validating vs job.phase_verifying: source distinction unclear, used "ตรวจสอบไฟล์" vs "ยืนยันความถูกต้อง".
- server.exit_killed: "ถูกปิดกะทันหัน" softens "killed" (process killed); confirm tone.
- mods.kind_chainload: "DLL แบบโหลดต่อกัน (chainload)" keeps the English term in parentheses; no Thai term exists.
- mods.ban_confirm: "ยืนยันเปิดใช้" (confirm turning on) drops the "anyway" nuance.

Source issues:
- settings.reduced_motion_description: "Off follows your system setting" is ambiguous (off = toggle off? or "Off" state follows system?).
- job.phase_validating vs job.phase_verifying: two near-synonyms without context.
- server_mode.hosted: no context for what "Hosted" means.
- network.playit_claim, network.state_claim: "เคลม" transliteration for "claim".
- network.restart_needed: "แจก" (hand out) for the address the server gives clients; may read too casual.

## vi-vn

- region.cn / region.global: "Trung Quốc đại lục" / "Toàn cầu"; Vietnamese players often keep "CN" / "Global"; unsure which HoYoPlay vi uses.
- home.choose_runner and other runner keys: "trình chạy" chosen for runner; may collide with "trình khởi chạy" (launcher) for some readers.
- notify.job_cancelled / job_done / job_failed: `{job}` arrives capitalised ("Cài đặt", "Cập nhật") mid-sentence; reads acceptably but a native should check.
- add.voice_packs: "Gói lồng tiếng"; game's vi term for voice-over packs not confirmed.
- home.banner_name / job.part / sizes keys: "X trên Y" for "X of Y"; "X/Y" is a terser alternative.
- mods.ban_*: "khóa" (lock) used for banning accounts; "cấm" is the literal alternative.
- mods.*: "nạp" for loading a DLL, since "tải" already means download elsewhere; mods.kind_chainload "DLL nạp chuỗi" is coined.

Source issues:
- settings.reduced_motion_description: "Off follows your system setting" is ambiguous.
- job.phase_validating vs job.phase_verifying: near-synonyms without context.
- network.playit_claim, network.state_claim: "Nhận agent" keeps "agent" in English; "tác nhân" is the literal alternative.
- network.restart_needed: "đưa ra" for "hands out"; "cung cấp" may be clearer.

## id-id

- home.preload / job.preload: "Pra-unduh" assumed to match HoYoPlay's Indonesian preload label; verify against the live launcher.
- job.repair / job.update: nouns ("Perbaikan", "Pembaruan") because `notify.job_*` puts `{job}` first as a noun.
- job.install: written as the noun "Instalasi" for the same reason; if it is also used as a button, "Instal" reads better there.
- voice.*: "Mandarin / Inggris / Jepang / Korea" follows common in-game style; the game may write "Bahasa Mandarin" etc.
- region.cn: "Tiongkok Daratan"; no official Indonesian name known for the CN server.
- notify.job_*: "{job} {name}" (e.g. "Pembaruan Genshin Impact (Global) selesai") reads fine only if `{name}` is an install name; unverified.
- "runner" and "prefix" kept in English as Linux gaming jargon; a native reviewer may prefer translations.
- settings.reduced_motion_description: source "Off follows your system setting" is ambiguous (is "Off" a state of this toggle, or a choice in a selector?); translated as "when off, follows your system setting".
- mods.kind_chainload: "DLL chainload" kept in English; mods.ban_* use "diblokir" for banned.

## tr-tr

- home.preload / job.preload: "Ön indir" / "Ön indirme" assumed; HoYoPlay's Turkish label not verified.
- job.*: nouns ("Onarım", "Güncelleme", "Kurulum", "Ön indirme") because `notify.job_*` uses `{job}` as a noun.
- notify.job_*, notify.launch_failed, notify.remove_failed, home.folder_missing, job.error_not_a_game, job.error_not_empty, job.error_not_writable, job.error_refused_folder: restructured as "...: {placeholder}" so no case suffix attaches to a placeholder; reads slightly stiff.
- home.banners / home.banner_name: "Afişler" for launcher promo banners; HoYoPlay Turkish might keep "Banner".
- region.cn / region.global: "Çin Anakarası" / "Global"; no official Turkish names known.
- launch_options.prefix: "Wine prefix'i" kept as jargon; "runner" translated as "çalıştırıcı", which may be unfamiliar to Linux users.
- job.speed: kept "MB/s"; Turkish software often writes "MB/sn".
- settings.reduced_motion_description: source "Off follows your system setting" is ambiguous; translated as "when off, follows your system setting".
- mods.add_hidden, mods.patch_on: Turkish "mod" means both mode and mod, so server modes are written "sunucu modu" here; check `server_mode.unknown` ("Bilinmeyen mod") for the same clash.
- mods.kind_chainload: "Zincirleme yüklenen DLL" is coined.
- network.error_download, error_exited, error_spawn, error_unsupported, log, state_downloading, restart_needed: restructured as "...: {placeholder}" so no case suffix attaches to a placeholder; reads stiff.
- network.playit_claim, network.state_claim: "sahiplen" for "claim"; "ajan" for agent may read odd ("aracı" is the alternative).

## it-it

Register: informal "tu" imperative, the norm in Italian consumer software. Decimal separator is `,`.

- home.preload / job.preload / job.error_no_preload: "Pre-installa" / "Pre-installazione"; Genshin's Italian launcher term is unverified (HoYoPlay may use "Pre-download" or "Pre-scarica").
- add.voice_packs / home.voice_pack_unknown: "Pacchetti vocali"; official Italian Genshin term unverified.
- region.cn / region.global: "Cina continentale" / "Globale"; no official Italian names for the server groups.
- all `runner` keys: "runner" left untranslated (Lutris/Bottles usage).
- notify.job_cancelled / job_done / job_failed: rewritten as "Operazione annullata/completata/non riuscita: {job} di {name}" because `job.*` nouns mix genders (Aggiornamento is masculine, the rest feminine), so a past participle after {job} can't agree.
- job.cancelled: "Annullato", a standalone status, with Annulla's verb rather than Collapse's "Cancellato".
- quit.keep: "No, annulla", Collapse's "No, cancella" with Annulla's verb; quit.confirm "Sì" fixes Collapse's "Si".
- server.error_advertise_port: "porta pubblicata" for "advertised port"; "annunciata" is the alternative.
- mods.kind_chainload, mods.kind_companion: "DLL a caricamento concatenato" / "Programma di accompagnamento" are coined.
- mods.*: "mod" treated as feminine (la mod), as the existing strings do; agreement follows (aggiunta, disattivala).

Source issues:
- settings.reduced_motion_description: "Off follows your system setting" is ambiguous; translated as "when off, follows the system setting".
- home.social_link: "Social link" is vague.
- network.playit_claim, network.state_claim: "rivendicare" for playit's "claim"; "associare" is the alternative.

## Every locale: Collapse pages, round 1

- game_settings.args_help: the new clause about double quotes must name the straight ASCII `"`, since that's the only quote the parser groups on; a locale's typographic quotes won't work in the field.
- notifications.empty: shortened to Collapse's "No new notifications", shown alone in large faded type in the empty drawer; check it reads as a status, not an instruction.

## Every locale: backgrounds

- home.loading_background, home.video_pause, home.video_play, settings.app_background, settings.custom_background, settings.ffmpeg_*, settings.force_static_background, settings.keep_video_playing, settings.select, settings.use_ffmpeg, settings.video_background: taken from Collapse's own translations where it has them; tr-tr, and the force-static, keep-playing and FFmpeg strings in de-de, es-es, fr-fr, it-it, ko-kr, pt-pt, ru-ru, th-th, vi-vn and zh-tw (English in Collapse's files) are ours and need review.
- settings.keep_video_playing: Collapse's English is "Keep Play Video When Unfocused"; translations should read as "keep the video playing while the window is unfocused".

## Every locale: backgrounds, review fixes

- home.change_game_location: Collapse's own translations where it has them; es-es, it-it, ko-kr, pt-pt, tr-tr and zh-tw are ours. It re-points the install at another folder and moves no files, so it must not read as "move".
- settings.path_not_utf8: ours in every locale. Shown when a picked file or folder's name can't be written to the settings file; it should tell the user to rename the file or folder, not that it's broken.
- settings.background_unsupported: ours in every locale. Names the formats Compass decodes (JPG, PNG, WebP) and video; keep the format names as they are.

## Every locale: several installs and the Open Shen pages

- installs.add, installs.picker: ours in every locale. The picker label names the band's install combo to screen readers; "Add an Install…" starts the install flow for a new install, not a download on its own.
- nav.mods, nav.server, nav.network: taken from the old `page.*` strings, title-cased in English to match Collapse's rail. nav.open_shen is the project's name and stays untranslated.
- server_mode.label, server_mode.offline_unavailable: ours in every locale. The reason sits under the disabled Offline item; it should read as "this client patch can't do it yet", not as an error.

## Every locale: launching in the Open Shen modes

- game_settings.hosted_address, game_settings.hosted_help, game_settings.hosted_invalid, game_settings.section_server, launch.*, launch_gate.accept: ours in every locale. `host[:port]`, `http://` and the example address stay as written; the help and the error must say the scheme is left out and the port is optional.
- launch_gate.cancel: copied from add.cancel. The dialog's title and text are mods.ban_title and mods.ban_description, shared with the Mods page.
- launch.patch_failed: a fixed sentence now, ending like launch.files_failed; the installer library's English reason goes to the log only.
- launch.restore_failed: says only that some of the game's own files couldn't be put back; it must not read as the game being broken.

## Every locale: the Mods page in Collapse's style

- mods.added, mods.adding, mods.ban_risk, mods.error_title, mods.library, mods.read_only: ours in every locale. mods.added, mods.ban_risk, mods.error_title and mods.read_only are info bar titles, so they should stay a few words; mods.adding is the dialog's status while a copy runs; mods.library is a section header.
- mods.ban_risk: the bar shows while mods are on for the official servers; it names a risk, not a ban that happened.
- English only: mods.add, mods.add_title, mods.ban_title, mods.add_kind, mods.add_loads_as, mods.patch and mods.gm_panel moved to Collapse's Title Case. The translations keep their own casing.

## Every locale: the Network page in Collapse's look

- network.share, network.status, network.restart_title, network.token_show, network.token_hide: ours in every locale. network.share heads the address a friend pastes into Hosted mode; network.restart_title titles the note that the running server still hands out its old address.
- network.methods, network.log, network.allow_new_accounts, network.frps_address, network.restart, network.firewall_allow, network.playit_claim, network.playit_open: only the English changed, to Collapse's Title Case for headers, labels and page buttons; check whether a locale's own Collapse strings title-case these too (id-id and tr-tr do elsewhere).

## Every locale: the Server page in Collapse's idiom

- server.download_failed, server.error_port, server.open_config, server.port_admin, server.port_game, server.port_http, server.region_name, server.section_config, server.section_ports, server.section_region, server.settings_locked, server.start_failed, server.tab_console, server.tab_settings, server.views: ours in every locale. Region is Open Shen's server region name, not the game's server region (Global, Mainland China); in zh-tw it must not collide with 伺服器. server.views names the Console and Settings tabs to screen readers.
- server.another_ctrl_c, server.force_stop_ellipsis, server.missing_title, server.idle_title, server.force_title, server.quit_title, terminal.paste_title: re-cased to Title Case in English only, as Collapse's page buttons and headers are; the translations keep their own casing.

## Every locale: launch safety

- home.restoring, job.error_settling, launch.discard_backup, launch.leftover_patch, launch.leftover_title, launch.restore_files, launch.server_not_ready, launch.stale_backup, notify.relocate_failed, notify.remove_kept: ours in every locale. `AstrolabeOrig.dll` stays as written. "Restore" puts the game's own file back; "Discard" renames an out-of-date copy aside, which Compass still keeps a backup of, so it must not read as losing data.
- English only: home.restoring and launch.leftover_title are Title Case as Collapse's buttons and headers are; the translations keep their own casing. launch.discard_backup and launch.restore_files are dialog buttons: Title Case in English since 12-11-2026 (DESIGN.md), each translation in its own casing.

## Every locale: Open Shen fixes

- nav.server_running: read out after "Server" for the rail item's running dot; taken from main's titlebar.server_running, which said the same on the old title bar chip.
- English only: network.idle_title, server_mode.local, server_mode.unknown and mods.empty_title moved to Title Case, and "Local Server" is spelled as the mode's name inside sentences (quit.description_server, server.error_no_install, server.missing_description). The translations keep their own casing.

## Every locale: launch safety, round 3

- job.error_settling_running, launch.folder_unreachable, launch.moved_aside, launch.server_in_use, launch.stale_title: ours in every locale. `Astrolabe.dll` and `AstrolabeOrig.dll` stay as written. launch.moved_aside: Compass renamed the file so the game isn't downgraded; "Repair" is the Game Repair job, as job.repair names it. launch.server_in_use: `{name}` is the other install's name.
- launch.stale_title: the dialog for an `AstrolabeOrig.dll` an official update left behind; it's a title, so English is Title Case.
- mods.error_other, mods.remove_failed: fixed sentences now, ending like launch.files_failed; the English reason goes to the log only.
- notify.relocate_failed: Change Game Location only re-points the install, so the sentence says it still points at its old folder, never that files weren't moved.
- id-id and tr-tr: home.restoring, launch.discard_backup, launch.leftover_title and launch.restore_files moved to sentence case, as those locales' other titles and buttons are. fr-fr and it-it: launch.stale_backup elides the article before `AstrolabeOrig.dll`.
- English only: launch.server_not_ready spells "Local Server" as the mode's name.

## Every locale: companion programs

- launch.companion_missing, launch.wrapping_conflict, mods.wrapping_conflict: ours in every locale. `{path}` is the companion's exe in the mod library. "Starts the game" means the mod, such as an FPS unlocker, launches the game itself in Compass's place.
- launch.companion_failed: ours in every locale. `{name}` is the mod's name, such as "FPS unlocker", after "a mod's program" as launch.companion_missing words it; the sentence is shown only when the program failed before the game started.
- mods.add_hidden_official: ours in every locale, the counterpart of mods.add_hidden for a mod that loads only on the official servers, such as an FPS unlocker that starts the game itself.

## Every locale: Quick Settings' mods and Custom Server

- home.custom_server, home.enable_gm_ui, home.enable_other_mods, home.open_to_lan, home.open_to_lan_help, home.server_address, mods.others_off, mods.others_off_title: ours in every locale. English is Title Case for the group title and switch labels, as Collapse's Quick Settings are.
- home.enable_other_mods: switches off every library mod for the install at once; "Other" means besides the GM UI, which has its own switch. mods.others_off must name it exactly as home.enable_other_mods reads, and "Quick Settings" as home.quick_settings does.
- home.open_to_lan: lets players on the same network join the Local Server; "LAN" may stay as is where the locale uses it. home.server_address is the Hosted server's address.
- home.startup_args is gone: Custom Start-up Arguments now lives only in Game Settings.
- mods.others_off, reworded in every locale: it sits above the patch row, which can still read Loaded, so it names the Mod Library as mods.library reads and says the client patch (mods.patch) isn't affected.

## Every locale: Hosted server URLs

- game_settings.hosted_help, game_settings.hosted_invalid, game_settings.hosted_placeholder, launch.hosted_invalid: reworded in every locale, replacing the "Launching in the Open Shen modes" rule for them. The address may now be an `http://` or `https://` URL or a bare `host[:port]`; `http://`, `https://`, `host[:port]` and the example addresses stay as written. The help must say that 8080 applies only to `host[:port]` with no port, not to a URL.
- game_settings.hosted_https_port, launch.hosted_https_port: new. A bare `host:443` is refused, since the patch would send it as plain http to an https port; `{url}` is the `https://` address to type instead. `https` and `443` stay as written.
- game_settings.hosted_help, reworded again in en-us and fr-fr so 8080 reads as applying only to a `host[:port]` with no port.

## Every locale: Offline mode

- launch.offline_admin, launch.offline_failed, launch.offline_other_server, launch.offline_server_running: ours in every locale. "Offline" is the server mode as server_mode.offline names it; es-es, fr-fr and the others that translate the mode keep its translated name. "Register" means writing the server's path and hash where the client patch looks for them (the Windows registry, or the Wine prefix's), not an account sign-up.
- launch.offline_keys, server.keys_missing and server.keys_title are gone: Compass now creates missing server keys itself.
- server.error_keys: new. Shown when Compass couldn't create the missing server keys, before a Local server start, an Offline launch or after a server download; `{folder}` is the server's `resources/keys` folder. "Keys" are the server's encryption key files, not keyboard keys or settings keys.
- launch.offline_other_server: `{path}` is another copy's server binary; "portable" is YS Compass run from a folder with a `portable` file beside it, keeping its data there.
- server_mode.offline_unavailable is gone: Offline is a normal choice in the server mode combo now.
- launch.offline_user_dir: new. The installer left `UserDir` unset or relative; "repair" is the installer's own repair, not a Compass action.
- launch.offline_downloading, server.offline_running: new. They keep an Offline game and the Server page's server or download from running at once; "Offline" as server_mode.offline reads, "Server page" as launch.offline_server_running says it.
- launch.offline_files is gone: an Offline launch now downloads a missing server itself.
- launch.offline_game_running: new. Only one install may play in Offline mode at a time, since every Offline game shares one server; "install" is a game install as Compass's rail lists them, "Offline" as server_mode.offline reads.
- server.error_keys_rejected: new. `{files}` is one or more file paths in the server's `resources/keys/client` folder, joined by ", ", that the server refuses to start with (a name with no key number, or a number used twice). Shown on a Local server start and an Offline launch; "client keys" are the server's key files for the game client, not keyboard keys.

## Every locale: the elevated helper

- launch.admin_declined, launch.admin_failed: ours in every locale. On Windows, YS Compass asks once at startup for administrator rights for a helper that starts the game and registers the Offline server; "the administrator prompt" is Windows's UAC prompt, and "helper" is that background program, not a person. "Offline" as server_mode.offline reads.
- home.env_ignored, launch.env_unsupported, launch.not_built and launch.windows_refused are gone: environment variables now reach the game on Windows.
- launch.offline_admin is gone: YS Compass no longer runs as administrator, and the helper writes the Offline registration.

## Every locale: dismissing one notification

- notifications.dismiss: new. The accessible name and tooltip of the close button on each row of the notifications drawer: "dismiss this notification", then `{name}`, the install it's about, and `{age}`, its age ("2 min ago"), so rows about one install still read apart. Every locale names the notification, so it never reads as closing or quitting the game.

## Every locale: choosing a custom background

- settings.select_image: new, replacing settings.select. The button under App Settings' Use Custom Background that opens the file picker for the background image or video; "image" is that picture file, not a disk image.

## Every locale: log level and Save Logs

- settings.log_level, settings.log_level_*, settings.save_logs, settings.save_logs_*: ours in every locale. `RUST_LOG`, `{path}` and `{error}` stay as written; `{error}` is the system's own reason, in English on Linux and in the user's language on Windows.
- settings.log_level_debug, settings.log_level_trace: id-id, it-it and de-de keep the English "Debug" and "Trace" as developer terms; check whether the others' translated words (Depuración, 调试, 追蹤...) read as log levels.
- settings.save_logs_no_downloads: names the system's Downloads folder as each OS shows it (Descargas, Téléchargements, Transferências, «Загрузки», 下载...); confirm the name on a localised system.
- pt-pt: "registo" for log, as the launch errors say it; the job errors say "log", so pick one.
- settings.additional_settings: the App Settings section heading above Log Level, worded as Collapse's own translations word its "Additional Settings" section; tr-tr "Ek Ayarlar" is ours, since Collapse has no Turkish.
- settings.save_logs_done: ends in a full stop like the other notifications, except th-th, which uses none.

## Every locale: launch environment variables

- launch_options.env, launch_options.env_add: new, Linux only. The heading and add button of a list of environment variables (name and value pairs) set for the game and its Wine or Proton runner on every launch.
- launch_options.env_name, launch_options.env_value, launch_options.env_value_unnamed, launch_options.env_remove, launch_options.env_remove_unnamed: new. Screen reader names for each row's boxes and remove button, never drawn. `{number}` is the row's position from 1, `{name}` the variable's name as typed (`DXVK_HUD`). The numbered forms also name rows that share a name, so they mustn't read as "unnamed".
- launch_options.env_name_placeholder, launch_options.env_value_placeholder: new. Placeholder text inside the two boxes of a row.
- launch_options.env_no_name, launch_options.env_bad_name, launch_options.env_bad_value, launch_options.env_duplicate: new. Errors under a row, each opening with "Not saved" because that row's change isn't written; the other rows still save. `{name}` is the variable's name.
- launch_options.env_prefix, launch_options.env_reserved: new. Errors under a row whose name Compass sets itself. env_prefix points at the Wine Prefix box above the list, so it uses launch_options.prefix's own wording; env_reserved says Compass sets that variable.

## Every locale: Wine prefix picker

- launch_options.prefix_browse: new. The button beside the Wine Prefix box that opens the system folder picker.

## Every locale: the shorter voice (12-11-2026)

The English was rewritten in the user's voice: one short sentence, "Unable to …" for failures, a statement plus a direct question for confirmations, no narration of what the launcher does next, and Title Case for every English button, header, title, label, tab, menu item and setting name. 251 English keys changed wording and 40 more only casing; 316 are unchanged and network.not_offered is gone. Of the 251, each locale retranslated between 187 and 212 (de 199, es 209, fr 200, id 211, it 210, ja 188, ko 187, pt 212, ru 188, th 204, tr 200, vi 202, zh-cn 194, zh-tw 194) and kept the rest, whose old translation still fit once the English only lost a contraction, an article or a second sentence the locale never had. Every locale needs native review.

- Keys retranslated: add.existing_message, add.no_space, add.other_region, game_settings.* (help, errors, status lines), home.* (banners, errors, the preload question, voice pack, update check), job.error_*, launch.* (every error and the two patch dialogs), launch_options.* (errors, descriptions, newer_version), mods.* (ban dialog, errors, hints, newer-version notes), network.* (errors, method descriptions, states, token buttons), notify.*, quit.*, remove.*, repair.files_failed.*, repair.idle, repair.results, server.* (errors, exit reasons, Terminate, the exit dialog), settings.* (errors, Exit, save logs), terminal.paste_description.
- Terms, every locale: Exit replaces Quit (quit.*, settings.quit, settings.close_quit, server.quit_*), Terminate replaces Force Stop (server.force_stop, server.force_stop_ellipsis, server.force_title, server.exit_forced, server.data_loss), and "on Official" names the server mode as server_mode.official reads. Check each locale's Terminate reads as a hard kill and stays apart from its Exit and Stop: de "Sofort beenden", fr "Arrêter immédiatement" and es/pt "Finalizar" are coined; ja/ko 強制終了/강제 종료, zh 终止/終止, ru "Завершить", tr "Sonlandır", id "Akhiri", it "Termina", th "ยุติ", vi "Chấm dứt".
- server.exit_killed: ja, ko, tr, zh-cn and zh-tw reworded it so "killed from outside" doesn't use the Terminate word.
- launch.leftover_title, launch.leftover_patch: "Custom Server Patch" is coined in every locale, built on its home.custom_server word (ko 사용자 지정 서버, ru «свой сервер»).
- launch.stale_backup, launch.stale_title: "backed up required module" is the backed-up `AstrolabeOrig.dll`; every locale's "required module" is literal, and zh-tw 模組 collides with its word for mod.
- mods.ban_description: "Terms of Service" is new in every locale except tr-tr, which keeps "kullanım koşulları".
- network.error_upnp_not_public: carrier-grade NAT is spelled out (de/es/id/it/ko); "CGNAT" may read better to the people who hit it.
- repair.idle, launch.offline_other_server: the quoted button and option names take each locale's own quotes (de „“, es/ru «», fr « », ja/zh-tw 「」, zh-cn “”, straight " elsewhere).
- network.error_frps_address: `host` and `host:port` now stay as written in de-de, es-es, fr-fr and pt-pt, which used to translate them.
- pt-pt: the new strings are pt-BR; the untouched ones still mixed in pt-PT (ficheiro, registo, guardar, Definições rápidas) until the final pass below made the whole file pt-BR.
- vi-vn: "game" became "trò chơi" in the reworded add.*, game_settings.*, overlay.* and repair.idle strings, matching the rest of the file.
- th-th: failures now read "ไม่สามารถ … ได้" throughout; older strings that still say "… ไม่สำเร็จ" should follow.
- English only, casing: add.keep_installing, add.locate, add.use_default, add.voice_packs, home.folder_missing_title, home.job_failed_title, home.preload_title, home.social*, home.voice_pack_title, job.progress, launch.discard_backup, launch.restore_files, launch_gate.accept, launch_options.env_name, launch_options.env_*_unnamed, mods.add_choose_file, mods.add_confirm, mods.add_start_*, mods.kind_companion, nav.server_running, network.method_lan, network.method_local_only, network.method_upnp, network.port_label, notifications.clear_all, notifications.dismiss, quit.keep, server.views, settings.appearance_system, settings.ffmpeg_locate_prompt, terminal.label.
- Collapse's own strings keep Collapse's wording, "!" included, against the voice above: add.existing_title, repair.done and the overlay.* pair. overlay.running_title takes each locale's Collapse translation of OverlayGameRunningTitle (pt-pt from Collapse's pt-BR, vi-vn with Collapse's "game"; tr-tr has no Collapse file and is ours). overlay.running_message and overlay.not_installed_* are Collapse's, trimmed to the not-installed case, so they're back to their earlier translations, with the page named as nav.launcher reads in fr-fr, id-id, th-th and vi-vn.
- Reworded in every locale after review: job.error_refused_folder (also refuses the folders above home), launch.companion_failed, launch.restore_failed, game_settings.unreadable, mods.add_dxvk (vkBasalt is a suggestion, not an instruction), mods.empty_description, mods.remove_description, network.error_upnp_refused, quit.description (any background job, not only a download), add.already_listed and repair.idle ("check", never "verify", per the DESIGN.md lexicon).
- "Select" replaces "Choose" in English (home.choose_runner, mods.add_choose_file, add.voice_title, add.voice_message); de-de, es-es, fr-fr, it-it, ja-jp and pt-pt moved to their "select" verb where they had used "choose".
- fr-fr and id-id: "launcher" inside sentences is now nav.launcher's word (lanceur, peluncur). ja-jp: every colon is full-width. id-id and tr-tr: mods.others_off_title, and id-id's server.start_failed, back to sentence case.
- English only, casing, after review: add.default_folder, job.phase_moving, job.phase_validating, network.idle_title, network.lan_addresses, network.state_claim, network.state_local, network.state_tunnels, server.download_preparing, server.downloading_binary, server.downloading_resources, server.idle_title.
- English only, after review: overlay.not_installed_title keeps Collapse's own wording, contractions included; the network.* strings say "computer" instead of "machine" (DESIGN.md lexicon), which most locales already did. game_settings.hosted_placeholder is now https://openshen.net in every locale, the example the help text gives.

## Every locale: the final string pass (12-11-2026)

The user's last pass on the English: US spelling, no pointers to the log, four strings that
misstated what happens, and Collapse's own wording wherever Collapse has the same string. Every
locale needs native review.

- English only, US spelling: job.cancelled, notify.job_cancelled, settings.about_license_link, settings.app_behaviour (DESIGN.md lexicon).
- Dropped the "see the log" sentence in every locale: job.error_download, job.error_files, job.error_other, job.error_stopped, launch.admin_failed, launch.files_failed, launch.offline_failed, launch.patch_failed, mods.error_other, mods.remove_failed, network.error_frp_proxy, network.error_upnp, remove.prefix_failed, server.download_error_executable, server.download_error_other, server.error_files, server.error_keys, server.error_spawn, server.exit_bad_config, server.exit_code, server.exit_failed, server.not_answering.
- Reworded to match what the launcher does: launch.offline_other_server ({path} is the server another launcher or the installer registered, and a portable YS Compass won't replace it; only an installed one does), job.error_link (install, update and repair jobs, not Open Shen), mods.others_off (only the other mods are off; the client patch still loads), home.voice_pack_unknown (a pack a newer launcher version saved, not one found on disk). server.port_busy: es-es, fr-fr, it-it and pt-pt moved to their "select" verb.
- add.voice_title, add.voice_message: Collapse's ChooseAudioLangTitle and ChooseAudioLangSubtitle, with the default named as English, since Compass ticks English first. es-es is Collapse's es-419 with its accents restored; pt-pt drops a stray colon; tr-tr is ours. "Choose" is back in English here, against the "Select" note above.
- Collapse's wording, English and translations, as `our key (Collapse key)`: add.cancel (Misc.Cancel), add.existing_title (Dialogs.ExistingInstallTitle), add.folder_message (Dialogs.LocateInstallSubtitle), add.folder_title (Dialogs.LocateInstallTitle), add.install (Misc.Install), add.keep_installing (Misc.NoKeepInstallIt), add.locate (Misc.LocateDir), add.locate_prompt (Dialogs.FolderDialogTitle1), add.next (Misc.Next), add.no_space (Dialogs.InsufficientDiskSubtitle), add.no_space_title (Dialogs.InsufficientDiskTitle), add.use_default (Misc.UseDefaultDir), game.genshin (GameClientTitles.Genshin Impact), game_settings.args (GenshinGameSettingsPage.CustomArgs_Subtitle), game_settings.fullscreen (GameSettingsPage.Graphics_Fullscreen), game_settings.no_settings (GenshinGameSettingsPage.OverlayFirstTimeSubtitle), game_settings.section_advanced (GenshinGameSettingsPage.CustomArgs_Title), game_settings.section_languages (GenshinGameSettingsPage.Language), game_settings.section_resolution (GenshinGameSettingsPage.Graphics_ResolutionPanel), game_settings.text_language (GenshinGameSettingsPage.LanguageText), game_settings.voice_language (GenshinGameSettingsPage.LanguageAudio), home.cancel (Misc.Cancel), home.change_game_location (HomePage.GameSettings_Panel2ChangeGameLocation), home.game_installation (HomePage.GameSettings_Panel2), home.game_running (HomePage.StartBtnRunning), home.install_game (HomePage.InstallBtn), home.loading_background (MainPage.LoadingBackgroundImage), home.never_played (HomePage.GamePlaytime_Stats_NeverPlayed), home.news_empty (HomePage.PostPanel_NoNews), home.next (Misc.Next), home.open_game_folder (HomePage.GameSettings_Panel1OpenGameFolder), home.open_screenshots (HomePage.GameSettings_Panel1OpenScreenshotFolder), home.pause_cancel (HomePage.PauseCancelBtn), home.playtime (HomePage.GamePlaytime_Display), home.playtime_stats (HomePage.GamePlaytime_Stats_Title), home.posts_events (HomePage.PostPanel_Events), home.posts_info (HomePage.PostPanel_Info), home.posts_notices (HomePage.PostPanel_Notices), home.preload_title (HomePage.PreloadTitle), home.previous (Misc.Prev), home.quick_settings (HomePage.GameSettings_Panel1), home.repair_game (HomePage.GameSettings_Panel2RepairGame), home.resume (HomePage.ResumeDownloadBtn), home.start_game (HomePage.StartBtn), home.uninstall_game (HomePage.GameSettings_Panel2UninstallGame), home.update_game (HomePage.UpdateBtn), job.cancelled (Misc.Cancelled), job.error_no_space (Dialogs.OperationErrorDiskSpaceInsufficientMsg), job.phase_downloading (Misc.Downloading), job.phase_finishing (Misc.FinishingUp), job.phase_verifying (Misc.Verifying), launch_gate.cancel (Misc.Cancel), launch_options.disabled (Misc.Disabled), launch_options.enabled (Misc.Enabled), mods.cancel (Misc.Cancel), nav.app_settings (MainPage.NavCtrlTitleSettings), nav.game_repair (GameRepairPage.PageTitle), nav.game_settings (GameSettingsPage.PageTitle), nav.launcher (HomePage.PageTitle), nav.menu (MainPage.NavigationMenu), nav.utilities (MainPage.NavigationUtilities), network.copied (UnhandledExceptionPage.CopyClipboardBtn2), notifications.clear_all (MainPage.NotifClearAll), notifications.empty (MainPage.NotifNoNewNotifs), overlay.running_message (GameRepairPage.OverlayGameRunningSubtitle), overlay.running_title (GameRepairPage.OverlayGameRunningTitle), quit.confirm (Misc.Yes), quit.description (Dialogs.EnsureExitSubtitle and EnsureExitSubtitle2, joined), quit.keep (Misc.NoCancel), quit.title (Dialogs.EnsureExitTitle), region.bilibili (GameClientRegions.Bilibili), region.cn (GameClientRegions.Mainland China), region.global (GameClientRegions.Global), remove.cancel (Misc.Cancel), remove.uninstall (Misc.Uninstall), remove.uninstall_message (Dialogs.UninstallGameSubtitle), remove.uninstall_title (Dialogs.UninstallGameTitle), repair.cancel (Misc.Cancel), repair.column_file (GameRepairPage.ListCol1), repair.done (GameRepairPage.Status7), repair.full_check (GameRepairPage.RepairBtn2Full), repair.idle (GameRepairPage.Status1), repair.none (GameRepairPage.StatusNone), repair.speed (Misc.Speed), repair.step_progress (GameRepairPage.PerProgressTitle1), repair.total_progress (GameRepairPage.TotalProgressTitle1), server.cancel (Misc.Cancel), settings.about (SettingsPage.About), settings.additional_settings (SettingsPage.Debug), settings.app_background (SettingsPage.AppBG), settings.app_behaviour (SettingsPage.AppBehavior_Title), settings.app_files (SettingsPage.AppFiles), settings.app_language (SettingsPage.Language), settings.app_themes (SettingsPage.AppThemes), settings.appearance (OOBEStartUpMenu.CustomizationSettingsStyleThemeHeader), settings.appearance_dark (SettingsPage.AppThemes_Dark), settings.appearance_light (SettingsPage.AppThemes_Light), settings.appearance_system (SettingsPage.AppThemes_Default), settings.close_minimize (SettingsPage.AppBehavior_PostGameLaunch_Minimize), settings.custom_background (SettingsPage.AppBG_Checkbox), settings.disabled (Misc.Disabled), settings.disclaimer (SettingsPage.Disclaimer), settings.disclaimer_text (SettingsPage.Disclaimer1, the "miHoYo / HoYoverse" link text, Disclaimer2 and Disclaimer3, joined), settings.enabled (Misc.Enabled), settings.ffmpeg_installed (SettingsPage.VideoBackground_FFmpegInstallStatus_Installed), settings.ffmpeg_locate (Dialogs.Media_VideoFFmpegCodecPrepareLocateBtn), settings.ffmpeg_locate_prompt (Dialogs.Media_VideoFFmpegCodecPrepareLocateDialog), settings.ffmpeg_not_installed (SettingsPage.VideoBackground_FFmpegInstallStatus_NotInstalled), settings.ffmpeg_status (SettingsPage.VideoBackground_FFmpegInstallStatus), settings.force_static_background (SettingsPage.VideoBackground_ForceStaticImageOverVideoBackground), settings.keep_video_playing (HomePage.BgContextMenu_KeepPlayVideoOnUnfocusText), settings.language (OOBEStartUpMenu.CustomizationSettingsLanguageHeader), settings.quit (Misc.Taskbar_ExitApp), settings.use_ffmpeg (SettingsPage.VideoBackground_UseFFmpeg), settings.video_background (SettingsPage.VideoBackground), settings.window_size (SettingsPage.AppWindowSize), settings.window_size_normal (SettingsPage.AppWindowSize_Normal), settings.window_size_small (SettingsPage.AppWindowSize_Small), titlebar.close (Misc.Close), titlebar.minimize (SettingsPage.AppBehavior_PostGameLaunch_Minimize), voice.chinese (GenshinGameSettingsPage.VO_cn), voice.english (GenshinGameSettingsPage.VO_en), voice.japanese (GenshinGameSettingsPage.VO_jp), voice.korean (GenshinGameSettingsPage.VO_kr).
- Where Collapse's translation wasn't taken: tr-tr has no Collapse file, so all of the above is ours; strings Collapse leaves in English keep ours (mostly it-it, pt-pt, zh-tw); it-it keeps "Annulla" over Collapse's "Cancella", which reads as "delete", and "Precedente" over a typo; de-de keeps "Reparatur" over a typo; es-es keeps "Japonés"; ru-ru keeps its own region.cn and game_settings.fullscreen; id-id keeps repair.none, which Collapse renders as "unknown"; fr-fr keeps its home.playtime.
- Adapted from Collapse: the disk-space messages (add.no_space, job.error_no_space) drop the drive letter Compass can't name and run on one line; remove.uninstall_message, home.news_empty and quit.description are one line too; repair.idle drops Quick Check, which Compass doesn't have, and now says "verify", against the "check" note above; settings.quit and settings.about name YS Compass; add.keep_installing drops Collapse's leading "No," in id-id, ko-kr and pt-pt; home.preload_title keeps the lexicon's "Preload" in English only. fr-fr takes its no-break spaces and ja-jp its full-width colons throughout.
- settings.background_unsupported: worded after Collapse's Media_ExtNotSupportedTitle ("Background file is not supported") in every locale.
- vi-vn: Collapse says "game" where the rest of the file says "trò chơi"; the Collapse strings keep "game", add.voice_message and overlay.running_title included.
- notify.remove_failed now says the uninstall couldn't finish, not that the folder stayed: it also shows when only the Wine prefix couldn't be deleted.
- de-de and ru-ru keep their own add.use_default and add.locate: Collapse's push the folder step's buttons past the dialog's edges.
- English only: add.holds_install and game_settings.wineserver_running say "installation" for "install"; server.port_busy says "select" for "pick".
- Small fixes to Collapse's own text: id-id add.locate_prompt ("Pemsangan") and quit.title ("Aplikasii"), vi-vn quit.description ("muôn"), pt-pt quit.description (the accent in "críticas", before the pt-BR retake), ko-kr quit.description (spacing), it-it quit.confirm ("Si"); ko-kr job.error_no_space is ours, since Collapse's talks about installing; th-th game_settings.section_resolution drops a trailing colon; es-es notifications.clear_all and quit.title drop trailing spaces; de-de, es-es and ru-ru repair.idle take typographic quotes; ja-jp add.voice_message takes full-width parentheses. it-it home.pause_cancel keeps "Pausa/Annulla" over "Interrompi/Cancella".

## Every locale: final pass, review fixes (12-11-2026)

Every locale needs native review.

- Collapse's wording, English and translations: home.install_game ("Install/Locate Game"), quit.confirm ("Yes") and quit.keep ("No, Cancel"). ru-ru home.install_game and tr-tr's three are ours, since Collapse's ru-ru is English there and tr-tr has no file; it-it is "Sì" / "No, annulla" (see it-it).
- quit.description_server is gone: the exit dialog shows quit.description whether or not the Local Server runs, as Collapse has one message for it.
- launch.server_not_ready: dropped "See the Server page for details." in every locale, the last pointer to the log.
- launch.offline_other_server: "a portable copy" is now "a portable YS Compass" in every locale.
- mods.others_off_title: "Other Mods Disabled", since only the other mods are off; mods.others_off now names Quick Settings as home.quick_settings reads in de-de, es-es, fr-fr, it-it, ru-ru and th-th.
- pt-pt: every Collapse string retaken from Collapse's pt_BR.json (overlay.running_title back to "O Jogo Está em Execução!", repair.full_check "Verificação Completa"), the rest of the file moved to pt-BR (arquivo, configurações, salvar, log, gerund forms), and the page names quoted in other strings follow nav.*.
- it-it job.cancelled is "Annullato"; es-es, fr-fr and pt-pt keep Collapse's masculine "Cancelado"/"Annulé" as a standalone status (see each locale).

## Every locale: Hosted server status

- game_settings.hosted_checking, game_settings.hosted_online, game_settings.hosted_offline: new. The line under Game Settings' Hosted Server Address box while Compass asks the server for its `server.json`, then whether it answered. Collapse has no match; hosted_checking reuses each locale's network.detecting. ru-ru "в сети"/"не в сети", zh-tw 在線上 and the id-id, it-it, pt-pt and de-de loanwords online/offline need native review.
- game_settings.hosted_unreachable: new, with {first}, {second} and {third} the three origins a bare host was tried at (https://host, http://host, http://host:8080). The same sentence shows under the box and in the notification when a launch is refused. Modelled on home.update_check_failed_detail in each locale; every locale needs native review, pt-pt included, since it's worded in pt-BR like the rest of that file.

## Every locale: GM panel download

- mods.gm_downloading ({percent}), mods.gm_failed: new, under the Mods page's GM panel switch and Quick Settings' Enable GM UI. They follow launch_options.downloading_percent and launch_options.download_failed in each locale. "GM Panel" is a name, so en-us and id-id keep its Title Case inside the sentence; the other locales use their own casing for it, the same in both keys. Every locale needs native review.
- mods.gm_installed, mods.gm_not_installed: new, the GM panel's caption under both switches while it isn't downloading. Copied from settings.ffmpeg_installed and settings.ffmpeg_not_installed (Collapse's SettingsPage.VideoBackground_FFmpegInstallStatus_Installed and _NotInstalled), so they carry the same review flags.
- mods.gm_unavailable: removed, now that the panel can be downloaded.

## Every locale: following links in the game folder

- job.error_link: back to the wording before this change ("Unable to continue: {path} is a link. Replace it with a real file or folder."). It now shows for a link where a job writes a whole file, like a game dll linked to the user's own build, which jobs still refuse.
- job.error_link_into_game: new key, with the text job.error_link had on this branch. The link at `{path}` points into another game installation that Compass doesn't list, which a job would overwrite.
- job.error_links_changed: new. The Uninstall dialog listed the linked folders, and by the time Uninstall was clicked they had changed, so nothing was deleted and the dialog shows the new list.
- job.error_link_overlaps: new. The link at `{path}` points back into the game folder, or into the same folder another link already leads to.
- job.error_link_unreachable: new. The link at `{path}` is broken or loops, so its target can't be found.
- job.error_shared: new. The link or folder at `{path}` leads into another installation Compass lists, its data folder or a folder one of its own links leads to, so both games would share those files. "Shared" is in the sense of two installations using one folder, not sharing with another person.
- job.error_hard_link: new. A job that writes the game's files in place found `{path}` is a hard link, so writing it would change the other file too. "Hard link" is the file-system term (de Hardlink, es enlace físico, fr lien physique, it collegamento fisico, ja ハードリンク, ko 하드 링크, pt link físico, ru жёсткая ссылка, tr sabit bağlantı, vi liên kết cứng, zh-cn 硬链接, zh-tw 硬連結); check each reads as that and not as a web link.
- launch.patch_linked: new. An Open Shen launch refuses when the data folder or its `Plugins` folder is linked out of the game folder, naming the link; worded like launch.patch_failed plus job.error_linked_folder's "it is a link".
- remove.delete_linked: new checkbox label in the Uninstall dialog, Title Case in English, each locale's own casing like remove.delete_folder. Ticked, the game files behind the folder's links are deleted too. vi-vn says "game" as Collapse's vi_VN does, where the older job.* keys say "trò chơi".
- Every locale needs native review. "Follow" is the file-system sense (going through a link to what it points at); check each verb reads that way and not as following a person (de "folgen", es/it/pt "seguir", fr "suivre", ja たどる, ko 따라가다, ru «перейти по ссылке», tr "takip etmek", and zh-cn 访问 or zh-tw 存取, "access", since 跟随 read as following a person). pt-pt uses "Não foi possível", as the rest of the file does.

## Every locale: a foreign client patch

- launch.foreign_patch: new body of the "Custom Server Patch Detected" dialog when `Astrolabe.dll` is another server's patch, not the game's own and not Open Shen's. A statement and a direct question, like the other confirmations; "mod" is each locale's word from mods.add_confirm.
- launch.save_as_mod, launch.launch_anyway: new buttons in that dialog, Title Case in English, each locale's own casing like launch.restore_files. Save as Mod opens Add Mod with the file picked; Launch Anyway starts the game once with the file left in place. "Anyway" follows Collapse's ExtractAnyway in each locale where it reads as a button.
- launch.restore_download_failed: new notice when Restore Files can't download the game's own Astrolabe.dll; worded like launch.client_failed plus launch.moved_aside's second sentence.
- mods.add_foreign_name: new default name of the mod Save as Mod adds, the same words as launch.leftover_title without "Detected".
- Every locale needs native review. ja-jp このまま起動, ko-kr 그래도 실행, th-th เปิดต่อไป and vi-vn Vẫn khởi chạy carry "Launch Anyway" most loosely.

## Every locale: crediting Collapse Launcher

- settings.about_credit: new line under the licence line in App Settings' About, crediting Collapse Launcher for the design. "Collapse Launcher" is a name and stays in English everywhere. fr-fr says "inspiré de" and zh-tw 參考自 ("drawn from") where a literal "based on" read stiffly; check each reads as credit, not as YS Compass being a copy or a fork.
- settings.about_credit_link: new button under Read the License, opening Collapse Launcher's GitHub page. Title Case in English, each locale's own casing like settings.about_license_link.
- Every locale needs native review.

## Every locale: autopatch's own reason

- launch.client_refused: new. launch.client_failed with the reason autopatch sent after a colon, in each locale's colon style (fr-fr " : ", ja-jp and zh-* full-width "："). `{reason}` is autopatch's own text, in English, such as "No release yet.", so it isn't translated and brings its own full stop.
- server.download_refused: new, the Server page's and Offline's download error when autopatch sends a reason; "the server" is the Open Shen server program, as in server.download_error_executable.
- Every locale needs native review.

## Every locale: the Local Server without an installation

- launch.server_in_use_alone: new. A Local Server launch is refused because the server is running on the launcher's own settings, started while no installation was listed. Worded like launch.server_in_use with "without an installation" in place of "for {name}". zh-cn and zh-tw reword it as "running, not linked to any installation" (正在运行，未关联任何安装 / 正在執行，未關聯任何安裝) instead of a literal "without"; check every locale reads as the server having no installation, not as one missing.
- Every locale needs native review.

# Translation review

The 14 non-English locales are machine translations; every one needs native review. Per locale: keys whose translation is uncertain, and English source strings that look wrong or ambiguous.

## zh-cn

- installs.default_name, installs.empty_description: use the official name 原神 rather than "Genshin Impact"; confirm.
- region.cn: 官服 (vs B服). 国服 would also cover Bilibili, so 官服 was used; confirm what the region label should say.
- server_mode.hosted: 托管 is a guess; meaning of "Hosted" (a remote Open Shen server someone else runs?) is unclear from the source.
- home.banners, home.banner_name: 横幅 for launcher carousel images; 轮播图 is an alternative. Avoid confusion with wish banners (祈愿).
- launch_options.runner_label (and every "runner"): 运行器 has no established Chinese term for Wine/Proton runners.
- server.keys_missing: "stock keys" rendered as 自带的密钥 (keys shipped with Open Shen); confirm meaning.
- terminal.paste_description: 括号粘贴模式 is the usual term for bracketed paste but obscure to most users.
- server.error_region: "region name" here is Open Shen's config region, rendered as 区服名称 like the game regions; may need a distinct term.
- job.phase_validating vs job.phase_verifying: 正在检查文件 / 正在校验; source distinction between the two is unclear.
- Source: home.news vs home.posts_info: "News" heading over tabs including "Info" makes 新闻/资讯 close in meaning.
- game_settings.text_language, game_settings.voice_language, game_settings.windowed: 文本语言/语音语言/窗口 should match the game's own settings menu; confirm against the client.
- mods.kind_chainload, mods.kind_companion: 链式加载 DLL / 伴随程序 are coined; no established Chinese terms for these mod kinds.
- network.playit_claim, network.state_claim: 认领 for "claim", 代理 for agent; 代理 also means proxy, which frp uses elsewhere ({proxy}).

## zh-tw

- installs.default_name, installs.empty_description: use the official name 原神 rather than "Genshin Impact"; confirm.
- region.cn: 國服 (what Taiwan players call the mainland server); 陸服 is also common. region.bilibili B服 is the mainland nickname, may read oddly in Taiwan.
- add.region, region.unknown: "Region" rendered as 伺服器 (server), the game's own term in zh-tw, but it collides with the Open Shen "Server" page.
- server_mode.hosted: 託管 is a guess; meaning of "Hosted" is unclear from the source.
- launch_options.runner_label (and every "runner"): 執行器 has no established term for Wine/Proton runners.
- settings.data_folder: 資料目錄 chosen to avoid the awkward 資料資料夾.
- server.keys_missing: "stock keys" rendered as 隨附的金鑰; confirm meaning.
- terminal.paste_description: 括號貼上模式 for bracketed paste, obscure to most users.
- voice.*: 中文/英文/日文/韓文 assumed to match the zh-tw game's voice-language list; verify against the client.
- game_settings.text_language, game_settings.voice_language, game_settings.windowed: 文字語言/語音語言/視窗 should match the game's own settings menu; confirm against the client.
- mods.kind_chainload, mods.kind_companion: 鏈式載入 DLL / 伴隨程式 are coined; no established terms.
- mods.patch: 用戶端修補程式 follows Microsoft zh-tw style; 客戶端補丁 is the more casual gaming wording.
- network.error_files and tunnel keys: "tunnel" rendered 通道; 隧道 is also common in Taiwan networking docs.
- network.playit_claim, network.state_claim: 認領 for "claim".

## fr-fr

Typography: U+00A0 (no-break space) before `:` `;` `?` `!` `%` and inside « », applied consistently. Units use French symbols: Go, Mo, Mo/s, ko/s. Decimal separator is `,`.

- home.preload / job.preload / job.error_no_preload: "Pré-installer" / "Pré-installation" follows the French Genshin launcher as best recalled; HoYoPlay may say "Pré-télécharger". Check against current HoYoPlay FR.
- add.voice_packs / home.voice_pack_unknown: "Packs de voix"; the game's own French term for voice-over packs is unverified (may be "Ressources vocales" or similar).
- region.cn / region.global: "Chine" / "International"; the game has no official French names for these server groups. "Global" alone reads oddly as a French adjective without a noun.
- home.choose_runner and all `runner` keys: "runner" kept as an untranslated term (Lutris/Bottles usage); "exécuteur" sounds wrong to most users.
- home.version_unknown: "Inconnue" assumes it labels a version (feminine). If shown next to other nouns, gender may not fit.
- job.cancelled: "Annulée" agrees with "tâche" (feminine); wrong if displayed against a masculine noun.
- notify.job_*: "{job} de {name} annulée/terminée" relies on every `job.*` noun being feminine (Installation, Mise à jour, Réparation, Pré-installation). A new masculine job name would break agreement.
- server.exit_killed: "tué" is standard for processes but blunt; "arrêté de force" is an alternative, but would clash with server.exit_forced.
- server.keys_missing: "clés d'origine" for "stock keys"; meaning of "stock" (default vs. shipped by upstream) is unclear.
- terminal.paste_description: "collage délimité (bracketed paste)"; no established French term, English kept in parentheses.
- quit.keep: rendered "Ne pas quitter" (keep the app running), since "Continuer" was ambiguous next to a running download.
- mods.kind_chainload: "DLL en chargement chaîné" is a coined calque of "chainload".
- mods.patch_on: "Chargé en mode {mode}" assumes {mode} is a `server_mode.*` label ("Serveur local", "Hébergé").

Source issues:
- settings.reduced_motion_description: "Off follows your system setting" is ambiguous (Off = when disabled? or "Off" is a value?). Translated as "when off, follows the system setting".
- server.uptime_label: unclear whether {time} is a duration or a start timestamp; translated as duration.
- job.sizes: "{phase} {done} of {total} GB" reads awkwardly without a separator after {phase}; kept the source shape.
- home.social_link: "Social link" is vague; rendered "Réseau social".
- installs.unavailable / home.news_unavailable: "lands" is an idiom (ships); translated as "becomes available".
- installs.unavailable / home.news_unavailable / mods.unavailable: "lands" is an idiom (ships); translated as "becomes available".
- network.playit_claim, network.state_claim: "revendiquer" for playit's "claim"; "associer" may read more natural.
- network.frps_token: "Jeton" rather than "Token"; frp's docs and users mostly say "token".

## de-de

- format.percent: uses "{value} %" (DIN 5008 space); a no-break space would be better if the renderer wraps there.
- home.preload / job.preload: "Vorab-Download"; not verified against the current German Genshin/HoYoPlay wording.
- home.posts_notices: "Mitteilungen"; the German launcher's tab name may differ.
- server.another_ctrl_c / server.console_hint: kept "Ctrl" per the rules, though German keyboards label the key "Strg".
- server.error_advertise_port: "nach außen gemeldete Port" is a paraphrase of "advertised port"; check against the settings label it refers to.
- server.exit_killed: "von außen beendet" to separate it from exit_forced; source "killed" is jargon.
- server_mode.hosted: "Gehostet"; unclear whether this means a remote Open Shen server or a hosting service.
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
- settings.title, titlebar.launcher_settings, add.detect_hint: "launcher" kept in English; "lanzador" is the alternative.
- notify.job_done, notify.job_cancelled: "finalizada"/"cancelada" agree with the feminine job nouns (Instalación, Preinstalación, Reparación, Actualización); a new masculine job name would break agreement.
- region.cn: rendered "China"; the source "CN" may be meant as a short server tag.
- server.keys_missing: "claves de serie" for "stock keys" is a guess at the meaning (default keys shipped with Open Shen).
- terminal.paste_description: "pegado entre corchetes" is a literal rendering of "bracketed paste"; English term kept in parentheses.
- format.percent: "{value} %" with a space, per RAE; drop the space if the app prefers.
- Source, settings.reduced_motion_description: "Off follows your system setting" is ambiguous (does "Off" mean the toggle is off?); translated literally.
- mods.kind_chainload: "DLL de carga encadenada" is a coined calque.
- mods.ban_*: "banear"/"baneada" is gamer slang; "suspender" is the formal alternative.
- network.restart_needed: "anunciando" for "hands out" (the address given to clients); "facilitando" is an alternative.
- network.playit_claim, network.state_claim: "reclamar" for playit's "claim"; unverified against playit's own Spanish wording (if any).

## pt-pt

- Written in Brazilian Portuguese (pt-BR), as the app maps `pt-pt` to pt-BR; the file name may confuse European Portuguese reviewers.
- home.preload, job.preload, home.preload_offered, job.error_no_preload, job.error_update_first: "Pré-instalar"/"Pré-instalação" follows the EN launcher's "Pre-Install"; the official pt-BR launcher term is unconfirmed.
- notify.job_done, notify.job_cancelled, notify.job_failed: reworded as "Concluído: {job} de {name}." etc. because job nouns mix genders (Reparo is masculine, the rest feminine).
- home.choose_runner, launch_options.runner_*, launch.*runner*: "runner" kept in English; "executor" is the alternative.
- settings.title, titlebar.launcher_settings, add.detect_hint: "launcher" kept in English, common in pt-BR gaming.
- region.cn: rendered "China"; the source "CN" may be meant as a short server tag.
- server.keys_missing: "chaves padrão" for "stock keys" is a guess at the meaning.
- server.exit_killed: "encerrado à força" for "killed" (process kill); reads slightly stronger than force stop.
- terminal.paste_description: "colagem entre colchetes" is literal; English term "bracketed paste" kept in parentheses.
- Source, settings.reduced_motion_description: "Off follows your system setting" is ambiguous; translated literally.
- mods.kind_chainload: "DLL de carregamento encadeado" is a coined calque.
- mods.ban_*: "banir"/"banida" is gamer usage; "suspender" is the formal alternative.
- Written in pt-BR like the rest of the file (baixar, arquivo, log).
- network.playit_claim, network.state_claim: "reivindicar" for playit's "claim"; "vincular" may read more natural.

## ru-ru

- notify.detected.other: restructured as "Добавлено установок, найденных на этом компьютере: {count}." so the genitive plural reads for 2-4 and 5+ alike (and for 21, 31…, which CLDR would put in `one`).
- notify.detected.one: "Добавлена 1 установка…" assumes the app uses `.one` only for exactly 1; Russian CLDR `one` also covers 21, 31, which would print "1" wrongly only if the app substitutes the literal.
- remove.kept_more.other: "и ещё {count}" has no counted noun, so it reads for any number.
- home.repair: "Восстановить" / job.repair "Восстановление"; the Russian launcher may use "Проверить файлы" or "Исправить".
- home.preload: "Предзагрузка" used as both button and job name.
- notify.job_*: wrapped as "Задача «{job}» для {name} …" because job nouns differ in gender (Установка f, Обновление n).
- runner: transliterated "раннер" (Lutris usage); may read as jargon.
- server.error_region: added "латинских" to "lowercase letters"; assumes the server only accepts ASCII.
- server.error_advertise_port: "Публикуемый порт" for "advertised port"; check against the field label.
- server_mode.hosted: "На хостинге"; meaning of "Hosted" is unclear in the source.
- server.exit_killed: "убит" is Linux jargon, chosen to differ from exit_forced.
- settings.reduced_motion_description: source "Off follows your system setting" is ambiguous; rendered as "when off, the system setting is used".
- settings.speed_limit_unit: "КБ/с" (Russian unit convention) instead of "kB/s".
- mods.kind_chainload, mods.kind_companion: "DLL цепной загрузки" / "Сопутствующая программа" are coined; no established terms.
- network.playit_claim, network.state_claim: "привязать" for "claim" (bind the agent to the account), not a literal translation.
- network.log: "Журнал {tool}" puts the tool name in nominative after a noun; fine for Latin names, odd if {tool} ever becomes a Russian word.

## ja-jp

- installs.default_name, installs.empty_description: use the official name 原神 rather than "Genshin Impact"; confirm.
- add.region, region.unknown: rendered as サーバー (server), matching how the game's JP UI names Asia/America/Europe; "地域" would be a literal alternative.
- region.cn / region.global: 中国 / グローバル are descriptive; no official JP launcher names for these exist.
- home.play: ゲーム開始 follows HoYoPlay JP's button; check against the current launcher.
- home.update / job.update: 更新 chosen over アップデート; HoYoPlay JP uses both in places.
- notify.job_cancelled / job_done / job_failed: `{job}` is a noun (インストール, 更新, 修復, 事前ダウンロード) inserted after の; reads fine for those four, would break if `{job}` ever holds a verb phrase.
- server_mode.hosted: ホスト is ambiguous (host vs. hosted); meaning of "Hosted" mode isn't clear from the source.
- terminal.paste_description: ブラケットペースト is a technical calque; terminal users may know it, others won't.
- server.keys_missing: 標準キー for "stock keys" is a guess at the meaning (default/bundled keys).
- Source: home.offline says "Install and Update come back" without saying they are buttons; ambiguous in any language.
- game_settings.voice_language, game_settings.window_mode: ボイス言語/ウィンドウモード should match the game's own settings menu; confirm against the client.
- mods.kind_companion: 同時起動プログラム describes what it does rather than translating "companion"; mods.kind_chainload チェーンロード is a transliteration.
- network.playit_claim, network.state_claim: 登録 for "claim"; literal 申請/取得 read wrong, but 登録 loses the ownership nuance.
- network.error_upnp_not_public: "public" rendered as グローバルアドレス (the usual JP term) rather than 公開アドレス.

## ko-kr

- installs.default_name, installs.empty_description: use the official name 원신 rather than "Genshin Impact"; confirm.
- add.region, region.unknown: rendered as 서버 (server), as the game's KR UI does for Asia/America/Europe; 지역 would be a literal alternative.
- region.cn / region.global: 중국 / 글로벌 are descriptive; no official KR launcher names exist.
- home.play: 게임 시작 follows HoYoPlay KR's button; check against the current launcher.
- Particles after placeholders: used 은(는), 이(가), 을(를), (으)로 forms since the final consonant of `{path}`, `{name}`, `{version}` etc. is unknown at translation time; native review may prefer rephrasing to avoid them.
- notify.job_cancelled / job_done / job_failed: `{job}` assumed to be a noun (설치, 업데이트, 복구, 사전 다운로드).
- server_mode.hosted: 호스팅 is ambiguous; the meaning of "Hosted" mode isn't clear from the source.
- terminal.paste_description: 브래킷 붙여넣기 is a technical calque for bracketed paste.
- server.keys_missing: 기본 키 for "stock keys" is a guess (default/bundled keys).
- Source: home.offline says "Install and Update come back" without saying they are buttons; ambiguous in any language.
- game_settings.window_mode, game_settings.windowed: 화면 모드 for the field and 창 모드 for the windowed option, to keep the two apart; confirm against the game's display settings.
- mods.kind_chainload: 체인로드 is a transliteration; mods.kind_companion 동반 프로그램 is a literal calque.
- network.method_upnp and router keys: "router" rendered 공유기 (home-router term), not 라우터.
- network.playit_claim, network.state_claim: 등록 for "claim".

## th-th

Thai sentences end without a period (Thai convention); the source's sentence breaks become spaces.

- region.cn / region.global: "จีน" / "สากล"; Thai players often just say "CN" / "Global", unsure which the game's Thai UI uses.
- server_mode.hosted: "โฮสต์" is a loanword guess; meaning of "Hosted" (someone else's Open Shen server?) unclear from source.
- server_mode.official: "ทางการ" alone may read odd; "เซิร์ฟเวอร์ทางการ" is clearer but longer.
- notify.job_cancelled / job_done / job_failed: `{job}` is a verb label ("ติดตั้ง", "อัปเดต"), so used "{job} {name}: ..." pattern; a native may prefer "การ{job}".
- home.choose_runner / launch_options.runner_label (and other "runner" keys): "รันเนอร์" transliteration; no established Thai term.
- add.voice_packs: "แพ็กเสียงพากย์"; the game's Thai wording for voice-over packs not confirmed.
- home.play: "เริ่มเกม" assumed from the official launcher; not verified.
- job.phase_validating vs job.phase_verifying: source distinction unclear, used "ตรวจสอบไฟล์" vs "ยืนยันความถูกต้อง".
- settings.title / titlebar.launcher_settings: "ตัวเปิดเกม" for launcher; "Launcher" loanword also common.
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

- region.cn / region.global: "Trung Quốc" / "Toàn cầu"; Vietnamese players often keep "CN" / "Global"; unsure which HoYoPlay vi uses.
- server_mode.hosted: "Máy chủ được host" mixes in the loanword "host"; meaning of "Hosted" unclear from source.
- home.choose_runner and other runner keys: "trình chạy" chosen for runner; may collide with "trình khởi chạy" (launcher) for some readers.
- notify.job_cancelled / job_done / job_failed: `{job}` arrives capitalised ("Cài đặt", "Cập nhật") mid-sentence; reads acceptably but a native should check.
- home.play: "Bắt đầu"; the official launcher may use "Bắt đầu trò chơi".
- add.voice_packs: "Gói lồng tiếng"; game's vi term for voice-over packs not confirmed.
- server.console_hint / terminal.label: "bảng điều khiển" for console; also means "control panel", may be ambiguous.
- home.banner_name / job.part / sizes keys: "X trên Y" for "X of Y"; "X/Y" is a terser alternative.
- server.keys_missing: "khóa gốc" for "stock keys"; "khóa mặc định" may be clearer.
- mods.ban_*: "khóa" (lock) used for banning accounts; "cấm" is the literal alternative.
- mods.*: "nạp" for loading a DLL, since "tải" already means download elsewhere; mods.kind_chainload "DLL nạp chuỗi" is coined.

Source issues:
- settings.reduced_motion_description: "Off follows your system setting" is ambiguous.
- job.phase_validating vs job.phase_verifying: near-synonyms without context.
- network.playit_claim, network.state_claim: "Nhận agent" keeps "agent" in English; "tác nhân" is the literal alternative.
- network.restart_needed: "đưa ra" for "hands out"; "cung cấp" may be clearer.

## id-id

- home.preload / job.preload: "Pra-unduh" assumed to match HoYoPlay's Indonesian preload label; verify against the live launcher.
- home.repair / home.update: "Perbaiki" / "Perbarui" assumed from HoYoPlay Indonesian; job.repair / job.update use nouns ("Perbaikan", "Pembaruan") because `notify.job_*` puts `{job}` first as a noun.
- job.install: written as the noun "Instalasi" for the same reason; if it is also used as a button, "Instal" reads better there.
- voice.*: "Mandarin / Inggris / Jepang / Korea" follows common in-game style; the game may write "Bahasa Mandarin" etc.
- region.cn: kept as "CN"; no official Indonesian name known for the CN server.
- server_mode.hosted: "Di-host" is colloquial; meaning (a remote server someone else runs) is unclear from the source.
- notify.job_*: "{job} {name}" (e.g. "Pembaruan Genshin Impact (Global) selesai") reads fine only if `{name}` is an install name; unverified.
- "runner" and "prefix" kept in English as Linux gaming jargon; a native reviewer may prefer translations.
- settings.reduced_motion_description: source "Off follows your system setting" is ambiguous (is "Off" a state of this toggle, or a choice in a selector?); translated as "when off, follows your system setting".
- mods.kind_chainload: "DLL chainload" kept in English; mods.ban_* use "diblokir" for banned.

## tr-tr

- home.preload / job.preload: "Ön indir" / "Ön indirme" assumed; HoYoPlay's Turkish label not verified.
- home.repair / home.update: "Onar" / "Güncelle"; job.* use nouns ("Onarım", "Güncelleme", "Kurulum", "Ön indirme") because `notify.job_*` uses `{job}` as a noun.
- notify.job_*, notify.launch_failed, notify.remove_failed, home.folder_missing, job.error_not_a_game, job.error_not_empty, job.error_not_writable, job.error_refused_folder, server.error_advertise_host, server.error_region, server.keys_missing: restructured as "...: {placeholder}" so no case suffix attaches to a placeholder; reads slightly stiff.
- home.banners / home.banner_name: "Afişler" for launcher promo banners; HoYoPlay Turkish might keep "Banner".
- region.cn / region.global: kept "CN" / "Global"; no official Turkish names known.
- server_mode.hosted: "Barındırılan" is a guess at the source's meaning (a remote server someone else runs).
- server.exit_code: rephrased to "Sunucu kapandı (kod {code})" to avoid suffixing `{code}`.
- launch_options.prefix: "Wine prefix'i" kept as jargon; "runner" translated as "çalıştırıcı", which may be unfamiliar to Linux users.
- job.speed / settings.speed_limit_unit: kept "MB/s" / "kB/s"; Turkish software often writes "MB/sn".
- settings.reduced_motion_description: source "Off follows your system setting" is ambiguous; translated as "when off, follows your system setting".
- mods.add_hidden, mods.patch_on: Turkish "mod" means both mode and mod, so server modes are written "sunucu modu" here; check `server_mode.unknown` ("Bilinmeyen mod") for the same clash.
- mods.kind_chainload: "Zincirleme yüklenen DLL" is coined.
- network.error_download, error_exited, error_spawn, error_unsupported, log, state_downloading, restart_needed: restructured as "...: {placeholder}" so no case suffix attaches to a placeholder; reads stiff.
- network.playit_claim, network.state_claim: "sahiplen" for "claim"; "ajan" for agent may read odd ("aracı" is the alternative).

## it-it

Register: informal "tu" imperative, the norm in Italian consumer software. Decimal separator is `,`.

- home.preload / job.preload / job.error_no_preload: "Pre-installa" / "Pre-installazione"; Genshin's Italian launcher term is unverified (HoYoPlay may use "Pre-download" or "Pre-scarica").
- add.voice_packs / home.voice_pack_unknown: "Pacchetti vocali"; official Italian Genshin term unverified.
- region.cn / region.global: "Cina" / "Globale"; no official Italian names for the server groups.
- all `runner` keys: "runner" left untranslated (Lutris/Bottles usage).
- notify.job_cancelled / job_done / job_failed: rewritten as "Operazione annullata/completata/non riuscita: {job} di {name}" because `job.*` nouns mix genders (Aggiornamento is masculine, the rest feminine), so a past participle after {job} can't agree.
- job.cancelled: "Annullata" agrees with "operazione"; wrong if shown against a masculine noun.
- home.version_unknown: "Sconosciuta" assumes a version label (feminine).
- server.exit_killed: "terminato forzatamente" to avoid "ucciso"; near-duplicate of exit_forced wording.
- server.keys_missing: "chiavi predefinite" for "stock keys"; meaning of "stock" unclear.
- terminal.paste_description: "bracketed paste" kept in English; no common Italian term.
- quit.keep: "Non uscire" for "Keep running".
- server.error_advertise_port: "porta pubblicata" for "advertised port"; "annunciata" is the alternative.
- mods.kind_chainload, mods.kind_companion: "DLL a caricamento concatenato" / "Programma di accompagnamento" are coined.
- mods.*: "mod" treated as feminine (la mod), as the existing strings do; agreement follows (aggiunta, disattivala).

Source issues:
- settings.reduced_motion_description: "Off follows your system setting" is ambiguous; translated as "when off, follows the system setting".
- server.uptime_label: unclear whether {time} is a duration or a timestamp; translated as duration.
- job.sizes: no separator after {phase}; kept source shape.
- home.social_link: "Social link" is vague.
- installs.unavailable / home.news_unavailable: "lands" idiom (ships) translated as "arrives".
- installs.unavailable / home.news_unavailable / mods.unavailable: "lands" idiom (ships) translated as "arrives".
- network.playit_claim, network.state_claim: "rivendicare" for playit's "claim"; "associare" is the alternative.

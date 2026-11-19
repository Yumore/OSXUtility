# Android 功能幫助

AntiDefender 的 Android 頁面需要 Windows 上的 ADB，並要求你在手機上確認 USB 調試授權。連接多台裝置時，請在頁面手動選取目標；應用程式不會自動選取第一台裝置。

## 目前支援範圍

- 頁面可檢查 ADB、Android USB 裝置、固定清理策略中的組件狀態，並讀取通知渠道候選。只讀檢查不會修改手機。
- 僅對策略允許的固定組件提供預覽、備份、確認、掛起/恢復和寫後復核。它不是完整應用程式卸載器或手機病毒掃描器。
- Vivo/iQOO 快應用程式服務提供受限的備份、確認和復核流程；關閉時可能停止固定服務進程 `com.vivo.hybrid`。
- 通知渠道支援掃描、篩選、只讀預覽和多渠道關閉/恢復；每批先創建覆蓋目標的同裝置狀態備份，再逐項要求系統設定頁核對與寫後復讀。任一項失敗或狀態未知時停止後續項目。
- `android channels verify` 可只讀復核指令行顯式指定的渠道。它不會輸出通知正文或其他渠道，也不執行裝置修改；無法確認的狀態會顯示為未知。
- `android channels export` 默認將本次掃描的完整候選列表寫入新 JSON 檔案；可用 `--format tsv` 導出供 `verify/enable/disable --file` 使用的受限子集。JSON 上限為 4 MiB，TSV 上限為 1 MiB，均要求絕對路徑、已有普通父目錄並拒絕覆蓋；TSV 只含包名、渠道 ID、渠道名三列，超出 Rust 寫入入口 ID 字符集或長度限制的項目會省略並報告數量。兩種格式都不含裝置序列號、通知正文或原始系統響應。
- `android quickapp check`（別名 `list`）按固定策略清單顯示快應用程式的安裝、掛起和運行狀態；未知狀態明確顯示為未知，不讀取使用統計，也不輸出完整應用程式包清單或原始包名。
- 內置 38 條機型/版本記錄僅用於匹配和診斷，**目前可安全執行的配方為 0/38**。不會運行上游 Python，也不會自動點擊設定頁。
- `android check` 和 status JSON v6 僅從系統窗口策略中的明確布爾字段讀取鎖屏狀態；字段缺失、衝突或輸出異常時顯示無法確認。狀態摘要含 `stayOnWhilePluggedIn`（僅接受 0–7 數值）、`developerOptionsEnabled`（僅接受明確的 0/1）、`foldOpenLikely`（基於屏幕尺寸寬高比大於 0.8 的啓發式，不代表鉸鏈傳感器狀態）和 `backupAvailability`（`available_for_device`、`no_indexed_backups` 或 `unknown`）。備份字段只校驗目前型號最新有效記錄的裝置身份摘要；JSON 不含備份 ID、路徑、manifest 或 serial。無法確認的字段按 `null` 或 `unknown` 輸出並列入 `unavailableSections`（折疊判斷隨 `screen` 一並置空）。新增 `inputBlocked`：僅在 Xiaomi/Redmi/POCO 等小米系設備上透過不觸發使用者按鍵動作的 `KEYCODE_UNKNOWN` 探測；確認結果為 true/false，無法確認時為 null 並列入 `unconfirmedFields`。JSON 消費者需識別 `schemaVersion: 6`。
- `finish` 可在有同裝置插電常亮備份時恢復該值併發送 HOME 按鍵事件；事件已發送不代表已確認回到桌面。
- `dev-off` 按無線調試、開發者選項、USB 調試的順序執行，USB 調試最後關閉。連接斷開後無法復讀時，結果會標為未知；請在手機上檢查。
- `finish` 與 `dev-off` 已接入 GUI/CLI 流程，但尚未在真實裝置上驗證；執行結果仍需在手機端確認。
- 幫助頁包含首次連接、開發者選項和 USB 調試的本地分步引導；意見回饋入口僅為使用者主動點擊開啟的 AndroidAdCleaner GitHub 問題模板鏈接。
- 應用程式不會自動填表、生成或複製意見回饋草稿、附加裝置資訊或日誌，也不提供遠程診斷日誌上報。

## ADB 與 USB 驅動

- 優先使用本機已有 ADB；需要安裝時，只安裝配置中固定版本且通過 SHA-256 校驗的 Google Platform-Tools。
- Google/Samsung 驅動自動安裝受簽名發佈者白名單、硬件 ID 匹配、管理員權限和顯式確認限制。其他廠商只提供官方驅動來源，不會自動安裝未知簽名者的驅動。
- CLI `android usb scan` 可只讀匯總 Windows PnP 中識別到的 Android USB 接口、ADB 接口及異常/未知狀態；不輸出裝置標識、裝置名或原始 PnP 資料，不選取裝置或安裝驅動。
- 驅動安裝前先確認目標手機。PnPUtil 可能更新其他兼容裝置；取消或斷連後重新檢查裝置狀態，不要推斷安裝已完整成功。
- 華為和榮耀裝置若沒有 ADB 接口，請確認 USB 調試已開啓並接受授權，同時檢查開發者選項中的“僅充電模式下允許 ADB 調試”；通過對應手機助手安裝驅動後退出助手再重連。原生 HarmonyOS NEXT 5.0 及以上不在 Android ADB 支援範圍內，本應用程式不調用 HDC。

## CLI 檢查與備份指令

```powershell
.\antidefender-cli.exe android devices
.\antidefender-cli.exe android usb scan
.\antidefender-cli.exe android check --serial <SERIAL>
.\antidefender-cli.exe android ui-check --serial <SERIAL>
.\antidefender-cli.exe android ui-list --serial <SERIAL>
.\antidefender-cli.exe android ui-list --serial <SERIAL> --show-content
.\antidefender-cli.exe android ui-scan --serial <SERIAL>
.\antidefender-cli.exe android ui-scan --serial <SERIAL> --max-pages 20 --show-content
.\antidefender-cli.exe android channels --serial <SERIAL>
.\antidefender-cli.exe android channels export --serial <SERIAL> --output <ABSOLUTE_PATH.json>
.\antidefender-cli.exe android channels export --serial <SERIAL> --output <ABSOLUTE_PATH.tsv> --format tsv
.\antidefender-cli.exe android channels disable --serial <SERIAL> --channel <PACKAGE:CHANNEL_ID>
.\antidefender-cli.exe android channels disable --serial <SERIAL> --channel <PACKAGE:CHANNEL_ID> --channel <PACKAGE:CHANNEL_ID> --apply
.\antidefender-cli.exe android channels disable --serial <SERIAL> --channel <PACKAGE:CHANNEL_ID> --apply
.\antidefender-cli.exe android channels restore --serial <SERIAL> --backup <ID>
.\antidefender-cli.exe android channels restore --serial <SERIAL> --backup <ID> --apply
.\antidefender-cli.exe android channels verify --serial <SERIAL> --channel <PACKAGE:CHANNEL_ID>
.\antidefender-cli.exe android quickapp check --serial <SERIAL>
.\antidefender-cli.exe android quickapp --serial <SERIAL>
.\antidefender-cli.exe android status-json --serial <SERIAL>
.\antidefender-cli.exe android window-observe --serial <SERIAL>
.\antidefender-cli.exe android upstream-version-check
.\antidefender-cli.exe android explore --serial <SERIAL> --output <REPORT.json>
.\antidefender-cli.exe android adapt gen --report <REPORT.json> --selections <SELECTIONS.json>
.\antidefender-cli.exe android adapt draft list
.\antidefender-cli.exe android adapt check --id <DRAFT_ID>
.\antidefender-cli.exe android adapt draft show --id <DRAFT_ID>
.\antidefender-cli.exe android backup list
.\antidefender-cli.exe android backup inspect --id <BACKUP_ID> [--serial <SERIAL>]
.\antidefender-cli.exe android backup create --serial <SERIAL> --confirm
.\antidefender-cli.exe android backup export --id <BACKUP_ID> --output <ABSOLUTE_PATH>
.\antidefender-cli.exe android backup delete --id <BACKUP_ID> --confirm
.\antidefender-cli.exe android backup restore components --serial <SERIAL> --backup <ID> [--apply]
.\antidefender-cli.exe android backup restore quickapp --serial <SERIAL> --backup <ID> [--apply]
.\antidefender-cli.exe android backup restore stay-awake --serial <SERIAL> --backup <ID> [--apply]
```

`<SERIAL>` 是本機佔位符；請勿將真實裝置序列號複製到公開 issue、聊天或截圖。`ui-check` 只打印屏幕尺寸和節點計數，不會點擊或更改設定。

`ui-list` 默認仍只顯示聚合資訊。只有顯式指定 `--show-content` 才會在目前終端臨時顯示目前頁可見文字和標準開關狀態；內容不寫入操作日誌、報告或備份，不含裝置序列號、資源 ID 或原始 XML。默認隱藏 `com.android.systemui` 和未提供 package 歸屬的文字；顯式追加 `--include-systemui` 會一並顯示這些內容，可能含通知或其他個人資訊。自繪開關狀態不猜測，未知 checked 狀態顯示為未知；指令不點擊、不翻頁、不提供坐標或變更計劃。

`ui-scan` 對目前前台應用程式的已識別縱向列表逐屏讀取標準開關，默認最多 60 屏；可用 `--max-pages 1..60` 收窄頁數。此指令會滾動目前頁面，但不點擊開關或寫入系統設定；窗口歸屬變化、滾動區域不明確、頁面變化或出現滑塊/可調節控件時會停止。掃描結束後頁面停留在掃描位置。開關標籤和狀態默認隱藏，只有顯式指定 `--show-content` 才臨時輸出到終端；結果限 128 項和 32 KiB，不寫入本機日誌、報告或備份。未知開關狀態保持未知；單選框和無法唯一關聯標籤的控件不列入結果。

`window-observe` 默認隱藏窗口包名/組件名；顯式使用 `--show-owner` 仍僅顯示只讀歸屬提示，不證明頁面身份，也不授權點擊或修改裝置。`upstream-version-check` 訪問固定的 AndroidAdCleaner 上游版本端點，與本地遷移基線比較；不檢查 AntiDefender 更新，不下載/安裝，也不發送裝置字段。遠端仍可見請求源 IP。

`explore --output` 將受限的單屏探路摘要保存到新檔案。檢查並手工準備選取 JSON 後，`adapt gen`（等同於 `adapt draft save`）會復核輸入並在目前使用者目錄保存 Rust 機型草稿；草稿始終不可執行，不生成或運行 Python，也不連接或寫入手機。`adapt draft list/show` 用於列出或查看本機草稿。`adapt check`（也可寫作 `adapt draft check`）僅離線校驗已保存草稿及其探路報告，不連接手機，不能證明配方適用於真實裝置。上游會與手機界面交互的 `adapt check` 和配方執行器未開放；不要把離線自檢結果當作裝置兼容性確認。

`channels export` 默認生成候選 JSON（`schemaVersion: 1`），包含完整候選包名、渠道 ID、渠道名和數量；`--format tsv` 生成三列包名、渠道 ID、渠道名，可直接提供給 `channels verify|enable|disable --file`。TSV 會省略 ID 長於 256 字節或不符合 ASCII 字母數字及 `_-.:` 字符範圍的候選，並報告省略數量；需要完整候選時使用默認 JSON。JSON 檔案最多 4 MiB，TSV 檔案最多 1 MiB；兩者都要求絕對輸出路徑、已有普通父目錄和不存在的目標檔案。包名與渠道標識可能反映手機上安裝的應用程式；分享檔案前請自行檢查。導出只保存本次掃描結果，不含 serial、通知正文、系統原始響應或裝置寫入動作。

`channels disable` 可重復提供 `--channel PACKAGE:CHANNEL_ID`，每批最多 512 項；先重新掃描並展示全部目標預覽。不帶 `--apply` 時絕不修改手機。追加 `--apply` 後仍需在交互終端輸入程序顯示的精確確認短語，非交互終端拒絕執行。執行前會創建一份覆蓋全部目標渠道的本機備份，再逐項使用可識別的 Android 通知設定頁；每項都須確認應用程式歸屬、目標渠道標題和唯一開關，並在寫後復讀檢查。任一項失敗、頁面未知或結果不確定時停止後續項目；已完成的部分與備份 ID 會報告，不會宣稱整批成功。

`channels restore` 需要顯式提供目前同裝置備份 ID。程序從備份確定目標，即使關閉後的渠道不在目前候選列表中也能生成預覽；不會根據渠道名猜測目標。若任一備份渠道無法在目前裝置安全識別，預覽會失敗關閉。不帶 `--apply` 時僅展示預覽。追加 `--apply` 並在交互終端輸入精確確認短語後，執行前會先創建一份覆蓋全部目標的目前狀態備份，再按受支援的設定頁逐項恢復備份記錄中的啓用/關閉狀態並復讀。不恢復原始重要性等級。未知頁面、狀態變化、應用程式通知權限不明或副作用會停止後續操作，並保留備份；不會發送 HOME。

關閉和恢復如無法識別頁面、應用程式通知權限無法安全維持，或發現應用程式總開關/同應用程式其他渠道副作用，會拒絕操作或嘗試撤銷目前目標並停止批次。成功時輸出執行前備份 ID；部分完成會說明已處理數量、備份 ID 和停止原因。GUI 與 CLI 均執行逐項事務，批次不是原子操作；無法確認的 OEM 頁面不會按坐標或首個開關猜測。

`quickapp check` / `quickapp list` 只檢查隨應用程式固定的快應用程式策略項。包清單掃描失敗時指令會以錯誤退出，不會把未知誤報成未安裝；掛起或運行狀態讀取不完整時顯示“未知”。它不讀取 `dumpsys usagestats`，也不輸出原始包名或裝置序列號。

裝置變更必須先查看頁面預覽，再執行明確確認。多數現有 CLI 裝置寫操作使用 `--confirm`；`channels disable|restore` 和 `backup restore` 必須顯式加 `--apply` 才請求執行，並在交互終端再次輸入對應流程顯示的完整確認短語。沒有 `--apply` 時只預覽；非交互終端不能執行這兩類裝置寫入。`backup export` 是明確請求的本機檔案導出；`backup delete` 不帶 `--confirm` 時只預覽，帶 `--confirm` 後仍要求交互式精確確認。不要把斷連當作變更成功證明。

`android backup create --serial <SERIAL> --confirm` 會先列出可安全記錄的固定組件掛起狀態；輸入程序顯示的確認短語後才寫入本機備份目錄。確認前會再次掃描，狀態變化時拒絕創建。快照只含已驗證支援掛起的固定組件狀態，以及創建時可讀取的插電常亮值（僅接受 0–7）；不會保存應用程式資料、通知渠道或通知正文，也不會修改手機設定。此指令需要交互終端。

`android backup export --id <BACKUP_ID> --output <ABSOLUTE_PATH>` 只導出有效索引中的已驗證備份清單 JSON。導出內容包含裝置型號、系統版本、應用程式/組件標識與狀態、備份設定值及裝置身份摘要；不含明文序列號。目標路徑必須是絕對路徑，已有檔案不會被覆蓋；請謹慎保存，不要公開分享。

`android backup delete --id <BACKUP_ID> --confirm` 只刪除有效索引中的本機備份，不連接或修改手機。執行前必須在交互終端輸入完整確認短語；非交互環境拒絕執行。刪除要求備份目錄只含普通 `manifest.json`，含額外檔案或重解析點時拒絕，不遞歸刪除。刪除後重新讀取索引確認結果。

`android quickapp --serial <SERIAL>` 是 `android quickapp check --serial <SERIAL>` 的簡寫，保留上游省略動作時默認只讀檢查的語義；仍使用固定清單，不讀取使用統計或輸出完整應用程式列表。

`android backup restore components` 只處理備份中的固定組件掛起記錄，復用組件恢復預覽；其他備份記錄會列出跳過原因。`android backup restore quickapp` 只恢復精確匹配的 Vivo/iQOO 快應用程式服務設定，目標為關閉時預覽還會說明是否需要停止固定服務進程。兩種模式都要求顯式 `--serial` 和 `--backup`，恢復計劃會校驗備份屬於該裝置；`--apply` 之後還必須通過交互確認，執行前會按原有流程備份目前狀態並在變更後復核。中途取消或裝置斷開可能留下部分結果，請查看指令報告、裝置狀態和新備份。

這不是通用清單恢復器：僅支援明確實現的恢復類型。通知渠道需使用 `android channels restore` 並選取含有受支援渠道狀態的同裝置備份；插電常亮可通過 `android backup restore stay-awake --serial <SERIAL> --backup <ID> [--apply]` 單獨恢復。插電常亮入口只修改這一項，執行前保存目前值並復讀驗證，不發送 HOME。`android finalize finish` 仍是另外一個收尾流程，會恢復插電常亮併發送 HOME 按鍵事件。對沒有對應恢復類型的備份，不要嘗試把某個恢復模式當作其他類型的恢復方法。

## 隱私與限制

應用程式不會讀取通知正文，不會把裝置頁面內容自動發送到網路。意見回饋入口僅是無查詢參數的 GitHub 問題模板鏈接；開啟頁面不會自動填入、複製或提交內容。應用程式不生成意見回饋草稿，也不接入遠程診斷日誌上報。探路報告不保存頁面文字、控件 ID 或原始層級，但仍可能包含型號和系統版本；分享前請自行檢查。備份位於目前 Windows 使用者目錄。真實 Android 裝置、OEM 頁面差異和 USB 驅動安裝仍需要逐機驗證。

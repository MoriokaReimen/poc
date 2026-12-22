//! Every text on the screen, in each language.

use ratatui::layout::Size;

use crate::Language;

/// The screen texts of one language.
///
/// There is one constant of this type per language, so a missing translation does not compile.
/// A text with values is a function.
pub(crate) struct Texts {
    pub(crate) podcasts: &'static str,
    pub(crate) my_lists: &'static str,
    pub(crate) youtube_music: &'static str,
    pub(crate) downloads: &'static str,
    pub(crate) no_podcasts: &'static str,
    pub(crate) no_lists: &'static str,
    pub(crate) no_tracks: &'static str,
    pub(crate) no_downloads: &'static str,
    pub(crate) player: &'static str,
    pub(crate) nothing_is_playing: &'static str,
    /// The start of the status line, with the space at its start; the hints of the view follow.
    pub(crate) key_hints: &'static str,
    /// Below [`Texts::no_podcasts`]: what to do first.
    pub(crate) podcasts_guide: &'static str,
    /// Below [`Texts::no_lists`]: what to do first.
    pub(crate) lists_guide: &'static str,
    /// Below [`Texts::no_tracks`]: what to do first.
    pub(crate) tracks_guide: &'static str,
    /// Below [`Texts::no_downloads`]: what to do first.
    pub(crate) downloads_guide: &'static str,
    /// Below [`Texts::empty_list`]: what to do first.
    pub(crate) list_items_guide: &'static str,
    pub(crate) help: &'static str,
    pub(crate) go_to_tab: &'static str,
    pub(crate) next_tab: &'static str,
    pub(crate) move_selection: &'static str,
    pub(crate) open_or_play: &'static str,
    pub(crate) close_or_go_back: &'static str,
    pub(crate) add: &'static str,
    pub(crate) remove: &'static str,
    pub(crate) download: &'static str,
    pub(crate) pause_or_resume: &'static str,
    pub(crate) seek: &'static str,
    pub(crate) volume_and_mute: &'static str,
    pub(crate) speed: &'static str,
    /// The label of the storage chart in the Downloads tab (charts FR-9).
    pub(crate) storage: &'static str,
    pub(crate) add_to_list: &'static str,
    pub(crate) move_item: &'static str,
    pub(crate) rename_list: &'static str,
    pub(crate) check_for_updates: &'static str,
    /// The title of the search dialog, and the help text of its key.
    pub(crate) search: &'static str,
    pub(crate) no_matches: &'static str,
    pub(crate) search_keys: &'static str,
    /// The help text of the key that shows the description of an episode.
    pub(crate) episode_description: &'static str,
    /// In place of the description of an episode while it is loading.
    pub(crate) loading_description: &'static str,
    /// In place of the description of an episode that has none.
    pub(crate) no_description: &'static str,
    pub(crate) description_keys: &'static str,
    pub(crate) toggle_help: &'static str,
    pub(crate) quit: &'static str,
    pub(crate) add_podcast: &'static str,
    pub(crate) input_keys: &'static str,
    pub(crate) confirm_keys: &'static str,
    pub(crate) remove_podcast: &'static str,
    /// Takes a title.
    pub(crate) remove_question: fn(&str) -> String,
    /// Takes the input.
    pub(crate) invalid_feed_url: fn(&str) -> String,
    /// Takes a title.
    pub(crate) already_subscribed: fn(&str) -> String,
    /// Takes a URL.
    pub(crate) loading: fn(&str) -> String,
    /// Takes a title.
    pub(crate) subscribed: fn(&str) -> String,
    /// Takes a URL and a reason.
    pub(crate) cannot_load: fn(&str, &str) -> String,
    /// Takes a title.
    pub(crate) removed: fn(&str) -> String,
    /// Takes a reason.
    pub(crate) cannot_save_library: fn(&str) -> String,
    /// Takes the reason why the clipboard cannot be read (url-paste FR-6).
    pub(crate) cannot_paste: fn(&str) -> String,
    /// Takes the reason why the MCP server cannot start (mcp-server FR-5).
    pub(crate) cannot_start_mcp: fn(&str) -> String,
    pub(crate) not_a_feed: &'static str,
    pub(crate) no_audio: &'static str,
    pub(crate) queued: &'static str,
    pub(crate) failed: &'static str,
    pub(crate) downloaded: &'static str,
    /// Takes a title.
    pub(crate) download_finished: fn(&str) -> String,
    /// Takes a title and a reason.
    pub(crate) cannot_download: fn(&str, &str) -> String,
    pub(crate) incomplete_file: &'static str,
    /// Takes a title.
    pub(crate) cancelled: fn(&str) -> String,
    pub(crate) delete_file: &'static str,
    /// Takes a title.
    pub(crate) delete_question: fn(&str) -> String,
    /// Takes a title.
    pub(crate) deleted: fn(&str) -> String,
    /// Takes a title and the number of downloaded files.
    pub(crate) remove_with_files_question: fn(&str, usize) -> String,
    /// Takes a title and a reason.
    pub(crate) cannot_delete: fn(&str, &str) -> String,
    pub(crate) played: &'static str,
    /// Short for the volume, before a number in the player panel.
    pub(crate) vol: &'static str,
    /// Instead of the volume in the player panel while muted.
    pub(crate) mute: &'static str,
    /// Takes a title and a reason.
    pub(crate) cannot_play: fn(&str, &str) -> String,
    pub(crate) unsupported_format: &'static str,
    pub(crate) file_not_found: &'static str,
    pub(crate) no_audio_device: &'static str,
    pub(crate) audio_device_stopped: &'static str,
    pub(crate) new_list: &'static str,
    pub(crate) remove_list: &'static str,
    /// The title of the dialog; [`Texts::add_to_list`] is the help text of its key.
    pub(crate) choose_list: &'static str,
    pub(crate) remove_from_list: &'static str,
    /// Takes the name of a list.
    pub(crate) list_exists: fn(&str) -> String,
    /// Takes the name of a list.
    pub(crate) added_to: fn(&str) -> String,
    /// Takes the name of a list.
    pub(crate) already_in: fn(&str) -> String,
    pub(crate) empty_list: &'static str,
    pub(crate) choose_list_keys: &'static str,
    pub(crate) checking_for_updates: &'static str,
    /// Takes the number of new episodes.
    pub(crate) new_episodes: fn(usize) -> String,
    /// Takes a title and a reason.
    pub(crate) cannot_update: fn(&str, &str) -> String,
    pub(crate) add_track_url: &'static str,
    /// Takes the input.
    pub(crate) invalid_youtube_url: fn(&str) -> String,
    /// Takes the number of added tracks.
    pub(crate) added_tracks: fn(usize) -> String,
    pub(crate) remove_track: &'static str,
    /// Takes the URL of the installation guide.
    pub(crate) yt_dlp_not_installed: fn(&str) -> String,
    /// Takes the exit code.
    pub(crate) yt_dlp_exited: fn(i32) -> String,
    pub(crate) yt_dlp_timed_out: &'static str,
    /// Takes the number of deleted files.
    pub(crate) deleted_played: fn(usize) -> String,
    /// Takes the size of all files and the limit, both in MB.
    pub(crate) downloads_use: fn(u128, u64) -> String,
    /// Takes the size of the terminal and the smallest supported size.
    pub(crate) too_small: fn(Size, Size) -> String,
    /// The title of the About tab (about-tab FR-1).
    pub(crate) about: &'static str,
    /// Below `POC <version>` in the About tab.
    pub(crate) description: &'static str,
    /// The labels of the file locations in the About tab.
    pub(crate) config: &'static str,
    pub(crate) library: &'static str,
    pub(crate) media: &'static str,
    pub(crate) log: &'static str,
    /// The version of `yt-dlp` while it is checked, when it cannot be started, and when it failed.
    pub(crate) checking: &'static str,
    pub(crate) not_found: &'static str,
    pub(crate) unknown: &'static str,
    /// Instead of the URL of the MCP server when it could not start (mcp-server FR-6).
    pub(crate) not_running: &'static str,
    /// Takes the numbers of podcasts, episodes, tracks and lists, and the size of the files in MB.
    pub(crate) summary: fn(usize, usize, usize, usize, u64) -> String,
    /// Takes the highest daily listening time of the chart in minutes.
    pub(crate) listening_chart: fn(u64) -> String,
}

const EN: Texts = Texts {
    podcasts: "Podcasts",
    my_lists: "My Lists",
    youtube_music: "YouTube Music",
    downloads: "Downloads",
    no_podcasts: "No podcasts yet",
    no_lists: "No lists yet",
    no_tracks: "No tracks yet",
    no_downloads: "No downloads yet",
    player: "Player",
    nothing_is_playing: "Nothing is playing",
    key_hints: " ? Help  q Quit",
    podcasts_guide: "Press a to add a podcast feed URL.",
    lists_guide: "Press a to create a list.",
    tracks_guide: "Press a to add a YouTube Music URL.",
    downloads_guide: "Press d on an episode or track to download it.",
    list_items_guide: "Press p on an episode or track to add it.",
    help: "Help",
    go_to_tab: "Go to tab",
    next_tab: "Next tab",
    move_selection: "Move down/up",
    open_or_play: "Open or play",
    close_or_go_back: "Close or go back",
    add: "Add",
    remove: "Remove",
    download: "Download",
    pause_or_resume: "Pause or resume",
    seek: "Back 10 s/forward 30 s",
    volume_and_mute: "Volume, mute",
    speed: "Speed",
    storage: "Storage",
    add_to_list: "Add to a list",
    move_item: "Move item down/up",
    rename_list: "Rename list",
    check_for_updates: "Check for updates",
    search: "Search",
    no_matches: "No matches",
    search_keys: "Enter: Select  Up/Down: Move  Esc: Cancel",
    episode_description: "Episode description",
    loading_description: "Loading...",
    no_description: "No description",
    description_keys: "j/k: Scroll  Esc: Close",
    toggle_help: "Open or close help",
    quit: "Quit",
    add_podcast: "Add podcast",
    input_keys: "Enter: OK  Esc: Cancel",
    confirm_keys: "y: Yes  n: No",
    remove_podcast: "Remove podcast",
    remove_question: |title| format!("Remove \"{title}\"?"),
    invalid_feed_url: |text| format!("Invalid feed URL: {text}"),
    already_subscribed: |title| format!("Already subscribed: {title}"),
    loading: |url| format!("Loading {url}"),
    subscribed: |title| format!("Subscribed: {title}"),
    cannot_load: |url, reason| format!("Cannot load {url}: {reason}"),
    removed: |title| format!("Removed: {title}"),
    cannot_save_library: |reason| format!("Cannot save library: {reason}"),
    cannot_paste: |reason| format!("Cannot paste: {reason}"),
    cannot_start_mcp: |reason| format!("Cannot start MCP server: {reason}"),
    not_a_feed: "not an RSS or Atom feed",
    no_audio: "no audio episodes",
    queued: "queued",
    failed: "failed",
    downloaded: "downloaded",
    download_finished: |title| format!("Downloaded: {title}"),
    cannot_download: |title, reason| format!("Cannot download {title}: {reason}"),
    incomplete_file: "incomplete file",
    cancelled: |title| format!("Cancelled: {title}"),
    delete_file: "Delete file",
    delete_question: |title| format!("Delete the file of \"{title}\"?"),
    deleted: |title| format!("Deleted: {title}"),
    remove_with_files_question: |title, count| format!("Remove \"{title}\" and its {count} files?"),
    cannot_delete: |title, reason| format!("Cannot delete {title}: {reason}"),
    played: "played",
    vol: "Vol",
    mute: "Mute",
    cannot_play: |title, reason| format!("Cannot play {title}: {reason}"),
    unsupported_format: "unsupported format",
    file_not_found: "file not found",
    no_audio_device: "no audio device",
    audio_device_stopped: "the audio device has stopped",
    new_list: "New list",
    remove_list: "Remove list",
    choose_list: "Add to list",
    remove_from_list: "Remove from list",
    list_exists: |name| format!("List already exists: {name}"),
    added_to: |name| format!("Added to {name}"),
    already_in: |name| format!("Already in {name}"),
    empty_list: "This list is empty",
    choose_list_keys: "Enter: Add  Esc: Cancel",
    checking_for_updates: "Checking for updates",
    new_episodes: |count| format!("New episodes: {count}"),
    cannot_update: |title, reason| format!("Cannot update {title}: {reason}"),
    add_track_url: "Add YouTube Music URL",
    invalid_youtube_url: |text| format!("Invalid YouTube URL: {text}"),
    added_tracks: |count| format!("Added tracks: {count}"),
    remove_track: "Remove track",
    yt_dlp_not_installed: |url| format!("yt-dlp is not installed, see {url}"),
    yt_dlp_exited: |code| format!("yt-dlp exited with {code}"),
    yt_dlp_timed_out: "yt-dlp timed out",
    deleted_played: |count| format!("Deleted played files: {count}"),
    downloads_use: |total, limit| format!("Downloads use {total} MB, limit {limit} MB"),
    too_small: |size, min| format!("Terminal too small: {size} (need {min})"),
    about: "About",
    description: "Podcast player for the terminal",
    config: "Config",
    library: "Library",
    media: "Media",
    log: "Log",
    checking: "checking…",
    not_found: "not found",
    unknown: "unknown",
    not_running: "not running",
    summary: |p, e, t, l, mb| {
        format!("Podcasts {p}  Episodes {e}  Tracks {t}  Lists {l}  Files {mb} MB")
    },
    listening_chart: |n| format!("Listening, last 14 days (max {n} min)"),
};

const JA: Texts = Texts {
    podcasts: "ポッドキャスト",
    my_lists: "マイリスト",
    youtube_music: "YouTube Music",
    downloads: "ダウンロード",
    no_podcasts: "ポッドキャストはまだありません",
    no_lists: "リストはまだありません",
    no_tracks: "曲はまだありません",
    no_downloads: "ダウンロードはまだありません",
    player: "プレーヤー",
    nothing_is_playing: "再生していません",
    key_hints: " ? ヘルプ  q 終了",
    podcasts_guide: "a キーでポッドキャストのフィードURLを追加します。",
    lists_guide: "a キーでリストを作成します。",
    tracks_guide: "a キーで YouTube Music の URL を追加します。",
    downloads_guide: "エピソードや曲で d キーを押すとダウンロードします。",
    list_items_guide: "エピソードや曲で p キーを押すと追加します。",
    help: "ヘルプ",
    go_to_tab: "タブへ移動",
    next_tab: "次のタブ",
    move_selection: "下へ/上へ移動",
    open_or_play: "開く・再生",
    close_or_go_back: "閉じる・戻る",
    add: "追加",
    remove: "削除",
    download: "ダウンロード",
    pause_or_resume: "一時停止・再開",
    seek: "10秒戻る/30秒進む",
    volume_and_mute: "音量・ミュート",
    speed: "速度",
    storage: "容量",
    add_to_list: "リストに追加",
    move_item: "項目を下へ/上へ",
    rename_list: "リスト名を変更",
    check_for_updates: "更新を確認",
    search: "検索",
    no_matches: "一致する項目がありません",
    search_keys: "Enter: 選択  Up/Down: 移動  Esc: キャンセル",
    episode_description: "エピソードの説明",
    loading_description: "読み込み中...",
    no_description: "説明はありません",
    description_keys: "j/k: スクロール  Esc: 閉じる",
    toggle_help: "ヘルプを開く・閉じる",
    quit: "終了",
    add_podcast: "ポッドキャストを追加",
    input_keys: "Enter: 決定  Esc: キャンセル",
    confirm_keys: "y: はい  n: いいえ",
    remove_podcast: "ポッドキャストを削除",
    remove_question: |title| format!("「{title}」を削除しますか?"),
    invalid_feed_url: |text| format!("無効なフィードURL: {text}"),
    already_subscribed: |title| format!("登録済みです: {title}"),
    loading: |url| format!("読み込み中: {url}"),
    subscribed: |title| format!("登録しました: {title}"),
    cannot_load: |url, reason| format!("読み込めません: {url}: {reason}"),
    removed: |title| format!("削除しました: {title}"),
    cannot_save_library: |reason| format!("ライブラリを保存できません: {reason}"),
    cannot_paste: |reason| format!("貼り付けできません: {reason}"),
    cannot_start_mcp: |reason| format!("MCPサーバーを起動できません: {reason}"),
    not_a_feed: "RSS/Atomフィードではありません",
    no_audio: "音声のエピソードがありません",
    queued: "待機中",
    failed: "失敗",
    downloaded: "保存済み",
    download_finished: |title| format!("ダウンロードしました: {title}"),
    cannot_download: |title, reason| format!("ダウンロードできません: {title}: {reason}"),
    incomplete_file: "ファイルが不完全です",
    cancelled: |title| format!("キャンセルしました: {title}"),
    delete_file: "ファイルを削除",
    delete_question: |title| format!("「{title}」のファイルを削除しますか?"),
    deleted: |title| format!("ファイルを削除しました: {title}"),
    remove_with_files_question: |title, count| {
        format!("「{title}」と{count}個のファイルを削除しますか?")
    },
    cannot_delete: |title, reason| format!("削除できません: {title}: {reason}"),
    played: "再生済み",
    vol: "音量",
    mute: "ミュート",
    cannot_play: |title, reason| format!("再生できません: {title}: {reason}"),
    unsupported_format: "対応していない形式です",
    file_not_found: "ファイルが見つかりません",
    no_audio_device: "音声デバイスがありません",
    audio_device_stopped: "音声デバイスが停止しました",
    new_list: "新しいリスト",
    remove_list: "リストを削除",
    choose_list: "リストに追加",
    remove_from_list: "リストから削除",
    list_exists: |name| format!("同じ名前のリストがあります: {name}"),
    added_to: |name| format!("追加しました: {name}"),
    already_in: |name| format!("すでに入っています: {name}"),
    empty_list: "このリストは空です",
    choose_list_keys: "Enter: 追加  Esc: キャンセル",
    checking_for_updates: "更新を確認しています",
    new_episodes: |count| format!("新しいエピソード: {count}"),
    cannot_update: |title, reason| format!("更新できません: {title}: {reason}"),
    add_track_url: "YouTube MusicのURLを追加",
    invalid_youtube_url: |text| format!("無効なYouTubeのURL: {text}"),
    added_tracks: |count| format!("追加した曲: {count}"),
    remove_track: "曲を削除",
    yt_dlp_not_installed: |url| format!("yt-dlpがインストールされていません: {url}"),
    yt_dlp_exited: |code| format!("yt-dlpが終了コード{code}で終了しました"),
    yt_dlp_timed_out: "yt-dlpが応答しません",
    deleted_played: |count| format!("再生済みのファイルを削除しました: {count}"),
    downloads_use: |total, limit| format!("ダウンロードの合計 {total} MB (上限 {limit} MB)"),
    too_small: |size, min| format!("端末が小さすぎます: {size} ({min} が必要)"),
    about: "情報",
    description: "ターミナルで使うポッドキャストプレーヤー",
    config: "設定",
    library: "ライブラリ",
    media: "メディア",
    log: "ログ",
    checking: "確認中…",
    not_found: "見つかりません",
    unknown: "不明",
    not_running: "停止中",
    summary: |p, e, t, l, mb| {
        format!("ポッドキャスト {p}  エピソード {e}  曲 {t}  リスト {l}  ファイル {mb} MB")
    },
    listening_chart: |n| format!("再生時間 直近14日 (最大 {n} 分)"),
};

const ZH_CN: Texts = Texts {
    podcasts: "播客",
    my_lists: "我的列表",
    youtube_music: "YouTube Music",
    downloads: "下载",
    no_podcasts: "还没有播客",
    no_lists: "还没有列表",
    no_tracks: "还没有曲目",
    no_downloads: "还没有下载",
    player: "播放器",
    nothing_is_playing: "未在播放",
    key_hints: " ? 帮助  q 退出",
    podcasts_guide: "按 a 添加播客订阅地址。",
    lists_guide: "按 a 创建列表。",
    tracks_guide: "按 a 添加 YouTube Music 链接。",
    downloads_guide: "在单集或曲目上按 d 下载。",
    list_items_guide: "在单集或曲目上按 p 加入。",
    help: "帮助",
    go_to_tab: "转到标签页",
    next_tab: "下一个标签页",
    move_selection: "向下/向上移动",
    open_or_play: "打开或播放",
    close_or_go_back: "关闭或返回",
    add: "添加",
    remove: "删除",
    download: "下载",
    pause_or_resume: "暂停或继续",
    seek: "后退10秒/前进30秒",
    volume_and_mute: "音量、静音",
    speed: "速度",
    storage: "存储",
    add_to_list: "加入列表",
    move_item: "下移/上移项目",
    rename_list: "重命名列表",
    check_for_updates: "检查更新",
    search: "搜索",
    no_matches: "没有匹配项",
    search_keys: "Enter: 选择  Up/Down: 移动  Esc: 取消",
    episode_description: "单集简介",
    loading_description: "正在加载...",
    no_description: "没有简介",
    description_keys: "j/k: 滚动  Esc: 关闭",
    toggle_help: "打开或关闭帮助",
    quit: "退出",
    add_podcast: "添加播客",
    input_keys: "Enter: 确定  Esc: 取消",
    confirm_keys: "y: 是  n: 否",
    remove_podcast: "删除播客",
    remove_question: |title| format!("删除“{title}”?"),
    invalid_feed_url: |text| format!("无效的订阅地址: {text}"),
    already_subscribed: |title| format!("已订阅: {title}"),
    loading: |url| format!("正在加载: {url}"),
    subscribed: |title| format!("订阅成功: {title}"),
    cannot_load: |url, reason| format!("无法加载 {url}: {reason}"),
    removed: |title| format!("已删除: {title}"),
    cannot_save_library: |reason| format!("无法保存资料库: {reason}"),
    cannot_paste: |reason| format!("无法粘贴: {reason}"),
    cannot_start_mcp: |reason| format!("无法启动 MCP 服务器: {reason}"),
    not_a_feed: "不是 RSS 或 Atom 订阅",
    no_audio: "没有音频节目",
    queued: "排队中",
    failed: "失败",
    downloaded: "已下载",
    download_finished: |title| format!("下载完成: {title}"),
    cannot_download: |title, reason| format!("无法下载 {title}: {reason}"),
    incomplete_file: "文件不完整",
    cancelled: |title| format!("已取消: {title}"),
    delete_file: "删除文件",
    delete_question: |title| format!("删除“{title}”的文件?"),
    deleted: |title| format!("文件已删除: {title}"),
    remove_with_files_question: |title, count| format!("删除“{title}”和它的 {count} 个文件?"),
    cannot_delete: |title, reason| format!("无法删除 {title}: {reason}"),
    played: "已播放",
    vol: "音量",
    mute: "静音",
    cannot_play: |title, reason| format!("无法播放 {title}: {reason}"),
    unsupported_format: "不支持的格式",
    file_not_found: "找不到文件",
    no_audio_device: "没有音频设备",
    audio_device_stopped: "音频设备已停止",
    new_list: "新建列表",
    remove_list: "删除列表",
    choose_list: "加入列表",
    remove_from_list: "从列表移除",
    list_exists: |name| format!("列表已存在: {name}"),
    added_to: |name| format!("已加入: {name}"),
    already_in: |name| format!("已在列表中: {name}"),
    empty_list: "此列表为空",
    choose_list_keys: "Enter: 添加  Esc: 取消",
    checking_for_updates: "正在检查更新",
    new_episodes: |count| format!("新节目: {count}"),
    cannot_update: |title, reason| format!("无法更新 {title}: {reason}"),
    add_track_url: "添加 YouTube Music 地址",
    invalid_youtube_url: |text| format!("无效的 YouTube 地址: {text}"),
    added_tracks: |count| format!("已添加曲目: {count}"),
    remove_track: "删除曲目",
    yt_dlp_not_installed: |url| format!("未安装 yt-dlp，请参阅 {url}"),
    yt_dlp_exited: |code| format!("yt-dlp 已退出，代码 {code}"),
    yt_dlp_timed_out: "yt-dlp 超时",
    deleted_played: |count| format!("已删除播放过的文件: {count}"),
    downloads_use: |total, limit| format!("下载占用 {total} MB，上限 {limit} MB"),
    too_small: |size, min| format!("终端太小: {size} (需要 {min})"),
    about: "关于",
    description: "终端播客播放器",
    config: "配置",
    library: "媒体库",
    media: "媒体",
    log: "日志",
    checking: "检查中…",
    not_found: "未找到",
    unknown: "未知",
    not_running: "未运行",
    summary: |p, e, t, l, mb| format!("播客 {p}  单集 {e}  曲目 {t}  列表 {l}  文件 {mb} MB"),
    listening_chart: |n| format!("收听时间，最近 14 天 (最多 {n} 分钟)"),
};

impl Language {
    /// The screen texts of this language. [`Language::Auto`] gives the English ones.
    pub(crate) fn texts(self) -> &'static Texts {
        match self {
            Self::Auto | Self::En => &EN,
            Self::Ja => &JA,
            Self::ZhCn => &ZH_CN,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr_1_each_language_has_its_own_texts() {
        assert_eq!(Language::En.texts().quit, "Quit");
        assert_eq!(Language::Ja.texts().quit, "終了");
        assert_eq!(Language::ZhCn.texts().quit, "退出");
    }

    #[test]
    fn fr_2_auto_that_is_not_resolved_is_english() {
        assert_eq!(Language::Auto.texts().quit, "Quit");
    }

    #[test]
    fn fr_3_size_message_has_both_sizes() {
        let message =
            |language: Language| (language.texts().too_small)(Size::new(7, 123), Size::new(80, 24));
        assert_eq!(
            message(Language::En),
            "Terminal too small: 7x123 (need 80x24)"
        );
        assert_eq!(
            message(Language::Ja),
            "端末が小さすぎます: 7x123 (80x24 が必要)"
        );
        assert_eq!(message(Language::ZhCn), "终端太小: 7x123 (需要 80x24)");
    }

    #[test]
    fn url_paste_fr_6_cannot_paste_has_the_reason() {
        let message = |language: Language| (language.texts().cannot_paste)("no display");
        assert_eq!(message(Language::En), "Cannot paste: no display");
        assert_eq!(message(Language::Ja), "貼り付けできません: no display");
        assert_eq!(message(Language::ZhCn), "无法粘贴: no display");
    }
}

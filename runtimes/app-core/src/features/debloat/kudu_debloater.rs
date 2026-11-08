use crate::cancellation::CancellationToken;
use std::collections::BTreeSet;

pub const REMOVE_CONFIRMATION_PHRASE: &str = "REMOVE BLOATWARE";
pub const REMOVE_PROVISIONED_CONFIRMATION_PHRASE: &str = "REMOVE PROVISIONED BLOATWARE";
pub const MAX_SELECTED_PACKAGES: usize = 112;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KuduBloatwareDefinition {
    pub name: &'static str,
    pub package_name: &'static str,
    pub publisher: &'static str,
    pub category: &'static str,
    pub description: &'static str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduBloatwareCandidate {
    pub id: String,
    pub name: String,
    pub package_name: String,
    pub publisher: String,
    pub category: String,
    pub description: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduBloatwareProgressStatus {
    Removing,
    RemovingProvisioned,
    Removed,
    ProvisionedRemoved,
    AlreadyAbsent,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduBloatwareProgress {
    pub current: usize,
    pub total: usize,
    pub package_name: String,
    pub status: KuduBloatwareProgressStatus,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduBloatwareRemovalRequest {
    pub package_names: Vec<String>,
    pub confirmed: bool,
    pub confirmation_phrase: String,
    pub remove_provisioned: bool,
    pub provisioned_confirmation_phrase: String,
}

pub trait KuduDebloaterProvider: Send + Sync {
    fn scan(&self) -> Result<Vec<KuduBloatwareCandidate>, String>;

    fn remove(
        &self,
        request: &KuduBloatwareRemovalRequest,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduBloatwareProgress),
    ) -> Result<Vec<crate::win11_debloat::Win11DebloatAppRemovalResult>, String>;
}

/// Frozen metadata from Kudu's Debloater IPC contract.
pub const KUDU_BLOATWARE_CATALOG: &[KuduBloatwareDefinition] = &[
    KuduBloatwareDefinition {
        name: "3D Viewer",
        package_name: "Microsoft.Microsoft3DViewer",
        publisher: "Microsoft",
        category: "microsoft",
        description: "3D model viewer \u{2014} rarely used by most users",
    },
    KuduBloatwareDefinition {
        name: "Bing News",
        package_name: "Microsoft.BingNews",
        publisher: "Microsoft",
        category: "microsoft",
        description: "News aggregator with ads",
    },
    KuduBloatwareDefinition {
        name: "Bing Weather",
        package_name: "Microsoft.BingWeather",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Weather app with ads",
    },
    KuduBloatwareDefinition {
        name: "Clipchamp",
        package_name: "Clipchamp.Clipchamp",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Video editor \u{2014} promotes paid subscription",
    },
    KuduBloatwareDefinition {
        name: "Cortana",
        package_name: "Microsoft.549981C3F5F10",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Voice assistant \u{2014} uses background resources",
    },
    KuduBloatwareDefinition {
        name: "Feedback Hub",
        package_name: "Microsoft.WindowsFeedbackHub",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Feedback submission tool for Windows Insiders",
    },
    KuduBloatwareDefinition {
        name: "Get Help",
        package_name: "Microsoft.GetHelp",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Windows help app \u{2014} links to online support",
    },
    KuduBloatwareDefinition {
        name: "Mail and Calendar",
        package_name: "microsoft.windowscommunicationsapps",
        publisher: "Microsoft",
        category: "communication",
        description: "Built-in mail/calendar \u{2014} most users prefer Outlook or webmail",
    },
    KuduBloatwareDefinition {
        name: "Maps",
        package_name: "Microsoft.WindowsMaps",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Windows Maps \u{2014} most users prefer Google Maps in browser",
    },
    KuduBloatwareDefinition {
        name: "Microsoft News",
        package_name: "Microsoft.News",
        publisher: "Microsoft",
        category: "microsoft",
        description: "News feed with ads and tracking",
    },
    KuduBloatwareDefinition {
        name: "Microsoft Solitaire",
        package_name: "Microsoft.MicrosoftSolitaireCollection",
        publisher: "Microsoft",
        category: "gaming",
        description: "Solitaire with ads and Xbox integration",
    },
    KuduBloatwareDefinition {
        name: "Microsoft Tips",
        package_name: "Microsoft.Getstarted",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Tips app \u{2014} promotional content for Microsoft services",
    },
    KuduBloatwareDefinition {
        name: "Microsoft To Do",
        package_name: "Microsoft.Todos",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Task management \u{2014} redundant if using other tools",
    },
    KuduBloatwareDefinition {
        name: "Mixed Reality Portal",
        package_name: "Microsoft.MixedReality.Portal",
        publisher: "Microsoft",
        category: "microsoft",
        description: "VR/AR portal \u{2014} unnecessary without VR headset",
    },
    KuduBloatwareDefinition {
        name: "Movies & TV",
        package_name: "Microsoft.ZuneVideo",
        publisher: "Microsoft",
        category: "media",
        description: "Video player \u{2014} most users prefer VLC or MPC",
    },
    KuduBloatwareDefinition {
        name: "Office Hub",
        package_name: "Microsoft.MicrosoftOfficeHub",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Office promotion hub \u{2014} not the actual Office suite",
    },
    KuduBloatwareDefinition {
        name: "OneNote for Windows",
        package_name: "Microsoft.Office.OneNote",
        publisher: "Microsoft",
        category: "microsoft",
        description: "OneNote UWP app \u{2014} desktop version is separate",
    },
    KuduBloatwareDefinition {
        name: "Outlook (new)",
        package_name: "Microsoft.OutlookForWindows",
        publisher: "Microsoft",
        category: "communication",
        description: "New Outlook app \u{2014} replaces Mail, uses web version",
    },
    KuduBloatwareDefinition {
        name: "Paint",
        package_name: "Microsoft.MSPaint",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Windows Paint app \u{2014} remove only if you use a different image editor",
    },
    KuduBloatwareDefinition {
        name: "People",
        package_name: "Microsoft.People",
        publisher: "Microsoft",
        category: "communication",
        description: "Contact aggregator \u{2014} syncs with Microsoft account",
    },
    KuduBloatwareDefinition {
        name: "Phone Link",
        package_name: "Microsoft.YourPhone",
        publisher: "Microsoft",
        category: "communication",
        description: "Phone-to-PC app \u{2014} runs background services",
    },
    KuduBloatwareDefinition {
        name: "Power Automate",
        package_name: "Microsoft.PowerAutomateDesktop",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Desktop automation tool \u{2014} enterprise feature",
    },
    KuduBloatwareDefinition {
        name: "Quick Assist",
        package_name: "MicrosoftCorporationII.QuickAssist",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Remote assistance tool",
    },
    KuduBloatwareDefinition {
        name: "Skype",
        package_name: "Microsoft.SkypeApp",
        publisher: "Microsoft",
        category: "communication",
        description: "Skype UWP \u{2014} most users prefer Teams or Discord",
    },
    KuduBloatwareDefinition {
        name: "Sticky Notes",
        package_name: "Microsoft.MicrosoftStickyNotes",
        publisher: "Microsoft",
        category: "utility",
        description: "Sticky notes \u{2014} syncs with Microsoft account",
    },
    KuduBloatwareDefinition {
        name: "Teams (personal)",
        package_name: "MSTeams",
        publisher: "Microsoft",
        category: "communication",
        description: "Teams personal edition \u{2014} auto-starts and runs in background",
    },
    KuduBloatwareDefinition {
        name: "Voice Recorder",
        package_name: "Microsoft.WindowsSoundRecorder",
        publisher: "Microsoft",
        category: "media",
        description: "Simple voice recorder",
    },
    KuduBloatwareDefinition {
        name: "Widgets",
        package_name: "MicrosoftWindows.Client.WebExperience",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Taskbar widgets \u{2014} uses Edge WebView and background resources",
    },
    KuduBloatwareDefinition {
        name: "Xbox App",
        package_name: "Microsoft.XboxApp",
        publisher: "Microsoft",
        category: "gaming",
        description: "Xbox companion app",
    },
    KuduBloatwareDefinition {
        name: "Xbox Game Bar",
        package_name: "Microsoft.XboxGamingOverlay",
        publisher: "Microsoft",
        category: "gaming",
        description: "Game overlay \u{2014} adds input latency",
    },
    KuduBloatwareDefinition {
        name: "Xbox Speech to Text",
        package_name: "Microsoft.XboxSpeechToTextOverlay",
        publisher: "Microsoft",
        category: "gaming",
        description: "Xbox accessibility overlay",
    },
    KuduBloatwareDefinition {
        name: "Groove Music",
        package_name: "Microsoft.ZuneMusic",
        publisher: "Microsoft",
        category: "media",
        description: "Music player \u{2014} deprecated, replaced by Media Player",
    },
    KuduBloatwareDefinition {
        name: "Bing Search",
        package_name: "Microsoft.BingSearch",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Bing search integration \u{2014} web searches from taskbar",
    },
    KuduBloatwareDefinition {
        name: "Xbox (Gaming App)",
        package_name: "Microsoft.GamingApp",
        publisher: "Microsoft",
        category: "gaming",
        description: "Xbox PC app for game library and social features",
    },
    KuduBloatwareDefinition {
        name: "Edge Game Assist",
        package_name: "Microsoft.Edge.GameAssist",
        publisher: "Microsoft",
        category: "gaming",
        description: "Edge game overlay assistant",
    },
    KuduBloatwareDefinition {
        name: "Copilot",
        package_name: "Microsoft.Copilot",
        publisher: "Microsoft",
        category: "microsoft",
        description: "AI assistant \u{2014} runs background services and collects data",
    },
    KuduBloatwareDefinition {
        name: "Microsoft Journal",
        package_name: "Microsoft.MicrosoftJournal",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Digital journal app \u{2014} rarely used",
    },
    KuduBloatwareDefinition {
        name: "Dev Home",
        package_name: "Microsoft.Windows.DevHome",
        publisher: "Microsoft",
        category: "utility",
        description: "Developer setup tool \u{2014} unnecessary for most users",
    },
    KuduBloatwareDefinition {
        name: "Paint 3D",
        package_name: "Microsoft.MSPaint3D",
        publisher: "Microsoft",
        category: "microsoft",
        description: "3D painting app \u{2014} deprecated by Microsoft",
    },
    KuduBloatwareDefinition {
        name: "Print 3D",
        package_name: "Microsoft.Print3D",
        publisher: "Microsoft",
        category: "microsoft",
        description: "3D printing app \u{2014} rarely used",
    },
    KuduBloatwareDefinition {
        name: "Power BI",
        package_name: "Microsoft.MicrosoftPowerBIForWindows",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Business analytics \u{2014} enterprise feature",
    },
    KuduBloatwareDefinition {
        name: "Sway",
        package_name: "Microsoft.Office.Sway",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Presentation creator \u{2014} web-based alternative exists",
    },
    KuduBloatwareDefinition {
        name: "One Connect",
        package_name: "Microsoft.OneConnect",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Mobile plan management app",
    },
    KuduBloatwareDefinition {
        name: "Microsoft 365 Companions",
        package_name: "Microsoft.Microsoft365Companions",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Microsoft 365 promotional companion app",
    },
    KuduBloatwareDefinition {
        name: "Network Speed Test",
        package_name: "Microsoft.NetworkSpeedTest",
        publisher: "Microsoft",
        category: "utility",
        description: "Speed test \u{2014} web alternatives available",
    },
    KuduBloatwareDefinition {
        name: "Remote Desktop",
        package_name: "Microsoft.RemoteDesktop",
        publisher: "Microsoft",
        category: "utility",
        description: "Remote desktop UWP client",
    },
    KuduBloatwareDefinition {
        name: "Xbox Identity Provider",
        package_name: "Microsoft.XboxIdentityProvider",
        publisher: "Microsoft",
        category: "gaming",
        description: "Xbox sign-in framework \u{2014} only needed for Xbox games",
    },
    KuduBloatwareDefinition {
        name: "Xbox TCUI",
        package_name: "Microsoft.Xbox.TCUI",
        publisher: "Microsoft",
        category: "gaming",
        description: "Xbox UI framework \u{2014} only needed for Xbox games",
    },
    KuduBloatwareDefinition {
        name: "Alarms & Clock",
        package_name: "Microsoft.WindowsAlarms",
        publisher: "Microsoft",
        category: "utility",
        description: "Alarms and timer app \u{2014} remove if not needed",
    },
    KuduBloatwareDefinition {
        name: "PC Manager",
        package_name: "Microsoft.MicrosoftPCManager",
        publisher: "Microsoft",
        category: "microsoft",
        description: "PC optimization tool \u{2014} redundant with Kudu",
    },
    KuduBloatwareDefinition {
        name: "Copilot+ AI Hub",
        package_name: "Microsoft.Windows.Ai.Copilot.Provider",
        publisher: "Microsoft",
        category: "microsoft",
        description: "AI hub for Copilot+ PCs \u{2014} background AI services",
    },
    KuduBloatwareDefinition {
        name: "Family Safety",
        package_name: "MicrosoftCorporationII.MicrosoftFamily",
        publisher: "Microsoft",
        category: "microsoft",
        description: "Family safety and parental controls",
    },
    KuduBloatwareDefinition {
        name: "Dell SupportAssist",
        package_name: "DellInc.DellSupportAssistforPCs",
        publisher: "Dell",
        category: "oem",
        description: "Dell support tool \u{2014} heavy on resources and notifications",
    },
    KuduBloatwareDefinition {
        name: "Dell Digital Delivery",
        package_name: "DellInc.DellDigitalDelivery",
        publisher: "Dell",
        category: "oem",
        description: "Dell software delivery service",
    },
    KuduBloatwareDefinition {
        name: "Dell Command Update",
        package_name: "DellInc.DellCommandUpdate",
        publisher: "Dell",
        category: "oem",
        description: "Dell driver/BIOS updater",
    },
    KuduBloatwareDefinition {
        name: "HP Smart",
        package_name: "AD2F1837.HPPrinterControl",
        publisher: "HP",
        category: "oem",
        description: "HP printer management \u{2014} unnecessary without HP printer",
    },
    KuduBloatwareDefinition {
        name: "HP Wolf Security",
        package_name: "AD2F1837.HPWolfSecurity",
        publisher: "HP",
        category: "oem",
        description: "HP security suite \u{2014} redundant with Windows Defender",
    },
    KuduBloatwareDefinition {
        name: "Lenovo Vantage",
        package_name: "E046963F.LenovoCompanion",
        publisher: "Lenovo",
        category: "oem",
        description: "Lenovo system management \u{2014} heavy background services",
    },
    KuduBloatwareDefinition {
        name: "Lenovo Now",
        package_name: "E0469640.LenovoUtility",
        publisher: "Lenovo",
        category: "oem",
        description: "Lenovo utility tool",
    },
    KuduBloatwareDefinition {
        name: "McAfee",
        package_name: "McAfee",
        publisher: "McAfee",
        category: "oem",
        description: "Pre-installed antivirus \u{2014} redundant with Windows Defender",
    },
    KuduBloatwareDefinition {
        name: "Norton",
        package_name: "Norton",
        publisher: "NortonLifeLock",
        category: "oem",
        description: "Pre-installed antivirus \u{2014} redundant with Windows Defender",
    },
    KuduBloatwareDefinition {
        name: "WildTangent Games",
        package_name: "WildTangentGames",
        publisher: "WildTangent",
        category: "oem",
        description: "Pre-installed game platform \u{2014} adware-like behavior",
    },
    KuduBloatwareDefinition {
        name: "Disney+",
        package_name: "Disney.37853FC22B2CE",
        publisher: "Disney",
        category: "media",
        description: "Streaming app \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Spotify",
        package_name: "SpotifyAB.SpotifyMusic",
        publisher: "Spotify",
        category: "media",
        description: "Music streaming \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "TikTok",
        package_name: "BytedancePte.Ltd.TikTok",
        publisher: "ByteDance",
        category: "media",
        description: "Social media \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Instagram",
        package_name: "Facebook.InstagramBeta",
        publisher: "Meta",
        category: "communication",
        description: "Social media \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Facebook",
        package_name: "Facebook.Facebook",
        publisher: "Meta",
        category: "communication",
        description: "Social media \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Candy Crush Saga",
        package_name: "king.com.CandyCrushSaga",
        publisher: "King",
        category: "gaming",
        description: "Pre-installed game with microtransactions",
    },
    KuduBloatwareDefinition {
        name: "Candy Crush Friends",
        package_name: "king.com.CandyCrushFriends",
        publisher: "King",
        category: "gaming",
        description: "Pre-installed game with microtransactions",
    },
    KuduBloatwareDefinition {
        name: "Bubble Witch 3",
        package_name: "king.com.BubbleWitch3Saga",
        publisher: "King",
        category: "gaming",
        description: "Pre-installed game with microtransactions",
    },
    KuduBloatwareDefinition {
        name: "March of Empires",
        package_name: "Gameloft.MarchofEmpires",
        publisher: "Gameloft",
        category: "gaming",
        description: "Pre-installed game with microtransactions",
    },
    KuduBloatwareDefinition {
        name: "Asphalt 8",
        package_name: "Gameloft.Asphalt8Airborne",
        publisher: "Gameloft",
        category: "gaming",
        description: "Pre-installed game with microtransactions",
    },
    KuduBloatwareDefinition {
        name: "Caesars Slots",
        package_name: "PlaytikaSantaMonica.CaesarsSlotsFreeCasino",
        publisher: "Playtika",
        category: "gaming",
        description: "Pre-installed casino game",
    },
    KuduBloatwareDefinition {
        name: "Cooking Fever",
        package_name: "JEGOROVVLADIMIR.46390A297A2C4",
        publisher: "Nordcurrent",
        category: "gaming",
        description: "Pre-installed game with microtransactions",
    },
    KuduBloatwareDefinition {
        name: "Disney Magic Kingdoms",
        package_name: "GameloftSA.DisneyMagicKingdoms",
        publisher: "Gameloft",
        category: "gaming",
        description: "Pre-installed game with microtransactions",
    },
    KuduBloatwareDefinition {
        name: "FarmVille 2",
        package_name: "Zynga.FarmVille2CountryEscape",
        publisher: "Zynga",
        category: "gaming",
        description: "Pre-installed game with microtransactions",
    },
    KuduBloatwareDefinition {
        name: "Hidden City",
        package_name: "G5Entertainment.HiddenCity",
        publisher: "G5",
        category: "gaming",
        description: "Pre-installed game with microtransactions",
    },
    KuduBloatwareDefinition {
        name: "Royal Revolt",
        package_name: "flaaboronlineGmbH.RoyalRevolt2",
        publisher: "flaregames",
        category: "gaming",
        description: "Pre-installed game with microtransactions",
    },
    KuduBloatwareDefinition {
        name: "Netflix",
        package_name: "4DF9E0F8.Netflix",
        publisher: "Netflix",
        category: "media",
        description: "Streaming app \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Amazon Prime Video",
        package_name: "AmazonVideo.PrimeVideo",
        publisher: "Amazon",
        category: "media",
        description: "Streaming app \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Hulu",
        package_name: "HuluLLC.HuluPlus",
        publisher: "Hulu",
        category: "media",
        description: "Streaming app \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "LinkedIn",
        package_name: "7EE7776C.LinkedInforWindows",
        publisher: "LinkedIn",
        category: "communication",
        description: "Social media \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Twitter",
        package_name: "9E2F88E3.Twitter",
        publisher: "X Corp",
        category: "communication",
        description: "Social media \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Viber",
        package_name: "Viber.Viber",
        publisher: "Viber",
        category: "communication",
        description: "Messaging app \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Pandora",
        package_name: "PandoraMediaInc.29680B314EFC2",
        publisher: "Pandora",
        category: "media",
        description: "Music streaming \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "iHeartRadio",
        package_name: "ClearChannelRadioDigital.iHeartRadio",
        publisher: "iHeartMedia",
        category: "media",
        description: "Radio streaming \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "TuneIn Radio",
        package_name: "TuneIn.TuneInRadio",
        publisher: "TuneIn",
        category: "media",
        description: "Radio streaming \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Plex",
        package_name: "CAF9E577.Plex",
        publisher: "Plex",
        category: "media",
        description: "Media server client \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Sling TV",
        package_name: "SlingTV.SlingTV",
        publisher: "Sling TV",
        category: "media",
        description: "Live TV streaming \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Shazam",
        package_name: "ShazamEntertainmentLtd.Shazam",
        publisher: "Apple",
        category: "media",
        description: "Music recognition \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Duolingo",
        package_name: "D5EA27B7.Duolingo-LearnLanguagesforFree",
        publisher: "Duolingo",
        category: "utility",
        description: "Language learning \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Flipboard",
        package_name: "Flipboard.Flipboard",
        publisher: "Flipboard",
        category: "media",
        description: "News aggregator \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Adobe Photoshop Express",
        package_name: "AdobeSystemsIncorporated.AdobePhotoshopExpress",
        publisher: "Adobe",
        category: "utility",
        description: "Photo editor \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Autodesk SketchBook",
        package_name: "AutodeskSketchBook.SketchBook",
        publisher: "Autodesk",
        category: "utility",
        description: "Drawing app \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Drawboard PDF",
        package_name: "Drawboard.DrawboardPDF",
        publisher: "Drawboard",
        category: "utility",
        description: "PDF editor \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Fitbit",
        package_name: "Fitbit.FitbitCoach",
        publisher: "Fitbit",
        category: "utility",
        description: "Fitness tracker \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "PicsArt",
        package_name: "PicsArt-PhotoStudio.PicsArt-PhotoStudio",
        publisher: "PicsArt",
        category: "utility",
        description: "Photo editor \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "Amazon",
        package_name: "AmazonMobileLLC.AmazonShopping",
        publisher: "Amazon",
        category: "utility",
        description: "Shopping app \u{2014} pre-installed promotion",
    },
    KuduBloatwareDefinition {
        name: "WinZip",
        package_name: "WinZipComputing.WinZipUniversal",
        publisher: "WinZip",
        category: "utility",
        description: "Archive tool \u{2014} free alternatives available",
    },
    KuduBloatwareDefinition {
        name: "HP Desktop Support",
        package_name: "AD2F1837.HPDesktopSupportUtilities",
        publisher: "HP",
        category: "oem",
        description: "HP desktop support utilities",
    },
    KuduBloatwareDefinition {
        name: "HP Quick Drop",
        package_name: "AD2F1837.HPQuickDrop",
        publisher: "HP",
        category: "oem",
        description: "HP file transfer tool \u{2014} runs background services",
    },
    KuduBloatwareDefinition {
        name: "HP System Information",
        package_name: "AD2F1837.HPSystemInformation",
        publisher: "HP",
        category: "oem",
        description: "HP system info tool \u{2014} redundant with Windows",
    },
    KuduBloatwareDefinition {
        name: "HP Privacy Settings",
        package_name: "AD2F1837.HPPrivacySettings",
        publisher: "HP",
        category: "oem",
        description: "HP privacy configuration tool",
    },
    KuduBloatwareDefinition {
        name: "HP Support Assistant",
        package_name: "AD2F1837.HPSupportAssistant",
        publisher: "HP",
        category: "oem",
        description: "HP support tool \u{2014} heavy on resources and notifications",
    },
    KuduBloatwareDefinition {
        name: "HP Easy Clean",
        package_name: "AD2F1837.HPEasyClean",
        publisher: "HP",
        category: "oem",
        description: "HP keyboard lock for cleaning",
    },
    KuduBloatwareDefinition {
        name: "HP Sure Shield AI",
        package_name: "AD2F1837.HPSureShieldAI",
        publisher: "HP",
        category: "oem",
        description: "HP AI-based security \u{2014} redundant with Windows Defender",
    },
    KuduBloatwareDefinition {
        name: "HP AI Experience Center",
        package_name: "AD2F1837.HPAIExperienceCenter",
        publisher: "HP",
        category: "oem",
        description: "HP AI features hub",
    },
    KuduBloatwareDefinition {
        name: "HP WorkWell",
        package_name: "AD2F1837.HPWorkWell",
        publisher: "HP",
        category: "oem",
        description: "HP wellness and productivity tracker",
    },
    KuduBloatwareDefinition {
        name: "HP Power Manager",
        package_name: "AD2F1837.HPPowerManager",
        publisher: "HP",
        category: "oem",
        description: "HP battery management tool",
    },
    KuduBloatwareDefinition {
        name: "myHP",
        package_name: "AD2F1837.myHP",
        publisher: "HP",
        category: "oem",
        description: "HP account and device management",
    },
    KuduBloatwareDefinition {
        name: "Dell Mobile Connect",
        package_name: "DellInc.DellMobileConnect",
        publisher: "Dell",
        category: "oem",
        description: "Dell phone integration \u{2014} runs background services",
    },
    KuduBloatwareDefinition {
        name: "Lenovo Vantage Service",
        package_name: "E046963F.LenovoSettingsforEnterprise",
        publisher: "Lenovo",
        category: "oem",
        description: "Lenovo enterprise settings service",
    },
];

pub fn matches_known_package(installed_name: &str, known_name: &str) -> bool {
    installed_name.eq_ignore_ascii_case(known_name)
        || installed_name
            .get(..known_name.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(known_name))
            && installed_name
                .get(known_name.len()..)
                .is_some_and(|suffix| suffix.starts_with('.'))
}

pub fn scan_installed_packages(installed_names: &BTreeSet<String>) -> Vec<KuduBloatwareCandidate> {
    let installed_names = installed_names
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect::<BTreeSet<_>>();
    KUDU_BLOATWARE_CATALOG
        .iter()
        .filter_map(|definition| {
            let known_name = definition.package_name.to_ascii_lowercase();
            let package_name = installed_names
                .iter()
                .find(|installed| matches_known_package(installed, &known_name))?;
            Some(KuduBloatwareCandidate {
                id: package_name.clone(),
                name: definition.name.to_owned(),
                package_name: package_name.clone(),
                publisher: definition.publisher.to_owned(),
                category: definition.category.to_owned(),
                description: definition.description.to_owned(),
            })
        })
        .collect()
}

/// Revalidate a requested removal against a fresh current-user package snapshot.
pub fn validate_selected_packages(
    installed_names: &BTreeSet<String>,
    selected_names: &[String],
) -> Result<Vec<String>, String> {
    if selected_names.is_empty() || selected_names.len() > MAX_SELECTED_PACKAGES {
        return Err(format!(
            "所选应用数量必须介于 1 和 {MAX_SELECTED_PACKAGES} 项之间。"
        ));
    }
    let candidates = scan_installed_packages(installed_names);
    let mut seen = BTreeSet::new();
    let mut validated = Vec::with_capacity(selected_names.len());
    for name in selected_names {
        if !valid_package_name(name) || !seen.insert(name.to_ascii_lowercase()) {
            return Err("所选 AppX 包名无效或重复。".to_owned());
        }
        let candidate = candidates
            .iter()
            .find(|candidate| candidate.package_name.eq_ignore_ascii_case(name))
            .ok_or_else(|| format!("AppX 包 {name} 不在本次扫描的可移除候选中。"))?;
        validated.push(candidate.package_name.clone());
    }
    Ok(validated)
}

fn valid_package_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name.bytes().enumerate().all(|(index, byte)| {
            byte.is_ascii_alphanumeric() || (index > 0 && b"._-".contains(&byte))
        })
}

#[cfg(test)]
mod tests {
    use super::{
        matches_known_package, scan_installed_packages, validate_selected_packages,
        KUDU_BLOATWARE_CATALOG,
    };
    use std::collections::BTreeSet;

    #[test]
    fn catalog_matches_the_frozen_kudu_count_and_suffix_rule() {
        assert_eq!(KUDU_BLOATWARE_CATALOG.len(), 112);
        assert!(matches_known_package(
            "WildTangentGames.63435CFB65F55",
            "WildTangentGames"
        ));
        assert!(!matches_known_package(
            "WildTangentGamesExtra",
            "WildTangentGames"
        ));
    }

    #[test]
    fn scan_matches_known_names_case_insensitively_and_returns_stable_package_ids() {
        let installed = BTreeSet::from([
            "MICROSOFT.BINGNEWS".to_owned(),
            "WildTangentGames.63435CFB65F55".to_owned(),
            "Contoso.NotInKuduCatalog".to_owned(),
        ]);
        let candidates = scan_installed_packages(&installed);
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].package_name, "microsoft.bingnews");
        assert_eq!(candidates[0].id, candidates[0].package_name);
        assert_eq!(candidates[1].package_name, "wildtangentgames.63435cfb65f55");
    }

    #[test]
    fn removal_selection_requires_a_fresh_exact_scanned_candidate() {
        let installed = BTreeSet::from([
            "Microsoft.BingNews".to_owned(),
            "WildTangentGames.63435CFB65F55".to_owned(),
        ]);
        let selected =
            validate_selected_packages(&installed, &["microsoft.bingnews".to_owned()]).unwrap();
        assert_eq!(selected, ["microsoft.bingnews"]);
        assert!(validate_selected_packages(&installed, &["Microsoft.BingNews".to_owned()]).is_ok());
        assert!(validate_selected_packages(&installed, &["Contoso.Unknown".to_owned()]).is_err());
        assert!(
            validate_selected_packages(&installed, &["Microsoft.BingNews;Remove".to_owned()])
                .is_err()
        );
        assert!(validate_selected_packages(&installed, &[]).is_err());
        assert!(validate_selected_packages(
            &installed,
            &[
                "Microsoft.BingNews".to_owned(),
                "microsoft.bingnews".to_owned()
            ]
        )
        .is_err());
    }

    #[test]
    fn a_candidate_removed_after_scan_is_rejected() {
        let installed = BTreeSet::from(["Microsoft.BingNews".to_owned()]);
        let after_uninstall = BTreeSet::new();
        assert!(
            validate_selected_packages(&after_uninstall, &["Microsoft.BingNews".to_owned()])
                .is_err()
        );
        assert_eq!(scan_installed_packages(&installed).len(), 1);
    }
}

<#
    .SYNOPSIS
    Applies light or dark theme colors to a WPF window's resource dictionary.

    .DESCRIPTION
    Iterates over a predefined set of theme color categories and
    populates the window's Resources with SolidColorBrush entries keyed by
    category and resource name (e.g. "AppAccentColor"). Additionally loads and
    merges shared XAML styles from the script's SharedStylesSchema path if
    available. Also resolves the icon font: Segoe Fluent Icons on Windows 11
    and Segoe MDL2 Assets on Windows 10.

    .PARAMETER window
    The WPF Window whose resource dictionary will be populated.

    .PARAMETER usesDarkMode
    When $true, dark theme colors are applied; when $false, light theme colors.

    .EXAMPLE
    Set-WindowThemeResources -window $MainWindow -usesDarkMode $true

    .EXAMPLE
    Set-WindowThemeResources -window $Dialog -usesDarkMode $false
#>
# Sets resource colors for a WPF window based on dark mode preference
function Set-WindowThemeResources {
    param (
        $window,
        [bool]$usesDarkMode
    )

    $ThemeColor = @{
        App = @{
            AccentColor = @{ Light = '#3f51b5'; Dark = '#3f51b5' }
            BorderColor = @{ Light = '#dddddd'; Dark = '#dddddd' }
            BgColor     = @{ Light = '#fafafa'; Dark = '#fafafa' }
            FgColor     = @{ Light = '#212121'; Dark = '#212121' }
            IdColor     = @{ Light = '#757575'; Dark = '#757575' }
        }

        Card = @{
            BgColor = @{ Light = '#ffffff'; Dark = '#ffffff' }
        }

        Button = @{
            BorderColor       = @{ Light = '#3f51b5'; Dark = '#3f51b5' }
            BgColor           = @{ Light = '#3f51b5'; Dark = '#3f51b5' }
            DisabledColor     = @{ Light = '#bdbdbd'; Dark = '#bdbdbd' }
            HoverColor        = @{ Light = '#303f9f'; Dark = '#303f9f' }
            PressedColor      = @{ Light = '#283593'; Dark = '#283593' }
            TextDisabledColor = @{ Light = '#ffffff'; Dark = '#ffffff' }
        }

        SecondaryButton = @{
            BgColor           = @{ Light = '#ffffff'; Dark = '#ffffff' }
            DisabledColor     = @{ Light = '#f5f5f5'; Dark = '#f5f5f5' }
            HoverColor        = @{ Light = '#eeeeee'; Dark = '#eeeeee' }
            PressedColor      = @{ Light = '#e8eaf6'; Dark = '#e8eaf6' }
            TextDisabledColor = @{ Light = '#9e9e9e'; Dark = '#9e9e9e' }
        }

        CheckBox = @{
            BgColor     = @{ Light = '#f5f5f5'; Dark = '#f5f5f5' }
            BorderColor = @{ Light = '#9e9e9e'; Dark = '#9e9e9e' }
            HoverColor  = @{ Light = '#e8eaf6'; Dark = '#e8eaf6' }
        }

        ComboBox = @{
            BgColor           = @{ Light = '#ffffff'; Dark = '#ffffff' }
            HoverColor        = @{ Light = '#f5f5f5'; Dark = '#f5f5f5' }
            ItemBgColor       = @{ Light = '#ffffff'; Dark = '#ffffff' }
            ItemHoverColor    = @{ Light = '#f5f5f5'; Dark = '#f5f5f5' }
            ItemSelectedColor = @{ Light = '#e8eaf6'; Dark = '#e8eaf6' }
        }

        TextBox = @{
            BorderColor     = @{ Light = '#bdbdbd'; Dark = '#bdbdbd' }
            BgColor         = @{ Light = '#ffffff'; Dark = '#ffffff' }
            FocusColor      = @{ Light = '#ffffff'; Dark = '#ffffff' }
            HoverColor      = @{ Light = '#f5f5f5'; Dark = '#f5f5f5' }
            SideBorderColor = @{ Light = '#dddddd'; Dark = '#dddddd' }
        }

        ScrollBar = @{
            ThumbColor      = @{ Light = '#bdbdbd'; Dark = '#bdbdbd' }
            ThumbHoverColor = @{ Light = '#9e9e9e'; Dark = '#9e9e9e' }
        }

        TitleBar = @{
            ButtonHoverColor   = @{ Light = '#e8eaf6'; Dark = '#e8eaf6' }
            ButtonPressedColor = @{ Light = '#c5cae9'; Dark = '#c5cae9' }
            CloseHoverColor    = @{ Light = '#e81123'; Dark = '#e81123' }
            ClosePressedColor  = @{ Light = '#f1707a'; Dark = '#f1707a' }
            UnfocusedFgColor   = @{ Light = '#757575'; Dark = '#757575' }
        }

        Search = @{
            HighlightActiveColor = @{ Light = '#c5cae9'; Dark = '#c5cae9' }
            HighlightColor       = @{ Light = '#e8eaf6'; Dark = '#e8eaf6' }
        }

        Table = @{
            HeaderColor = @{ Light = '#f5f5f5'; Dark = '#f5f5f5' }
        }

        Icon = @{
            ErrorColor       = @{ Light = '#e81123'; Dark = '#e81123' }
            InformationColor = @{ Light = '#3f51b5'; Dark = '#3f51b5' }
            QuestionColor    = @{ Light = '#3f51b5'; Dark = '#3f51b5' }
            SuccessColor     = @{ Light = '#107c10'; Dark = '#107c10' }
            WarningColor     = @{ Light = '#ffb900'; Dark = '#ffb900' }
        }
    }

    $Theme = 'Light'
    $window.FontFamily = [System.Windows.Media.FontFamily]::new('Microsoft YaHei UI')
    $window.Resources['AppFontFamily'] = $window.FontFamily

    foreach ($Group in $ThemeColor.GetEnumerator()) {
        foreach ($Resource in $Group.Value.GetEnumerator()) {
            $ResourceName = $Group.Key + $Resource.Key
            $window.Resources[$ResourceName] = [System.Windows.Media.SolidColorBrush]::new(
                [System.Windows.Media.ColorConverter]::ConvertFromString($Resource.Value[$Theme])
            )
        }
    }

    # Segoe Fluent Icons ships only on Windows 11 (build >= 22000). 
    # On Windows 10, fall back to Segoe MDL2 Assets.
    $winBuild = Get-ItemPropertyValue 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' CurrentBuild
    $iconFontName = if ($winBuild -ge 22000) { 'Segoe Fluent Icons' } else { 'Segoe MDL2 Assets' }
    $window.Resources['AppIconFontFamily'] = [System.Windows.Media.FontFamily]::new($iconFontName)

    # Load and merge shared styles
    if ($script:SharedStylesSchema -and (Test-Path $script:SharedStylesSchema)) {
        $sharedXaml = Get-Content -Path $script:SharedStylesSchema -Raw
        $sharedReader = [System.Xml.XmlReader]::Create([System.IO.StringReader]::new($sharedXaml))
        try {
            $sharedDict = [System.Windows.Markup.XamlReader]::Load($sharedReader)
            $window.Resources.MergedDictionaries.Add($sharedDict)
        }
        finally {
            $sharedReader.Close()
        }
    }
}

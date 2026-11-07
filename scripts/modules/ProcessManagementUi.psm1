Set-StrictMode -Version Latest

$script:ProcessManagementBackendPath = Join-Path $PSScriptRoot 'ProcessManagement.psm1'
$script:ProcessManagementBackendModule = Import-Module -Name $script:ProcessManagementBackendPath -Function Get-DefenderProcessManagementSnapshot, Start-DefenderOpenFileResourceSearch, Stop-DefenderProcessTree -PassThru -Force -ErrorAction Stop

function New-DefenderProcessManagerButton {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Text,
        [Parameter(Mandatory = $true)][int]$Width,
        [switch]$Primary
    )

    $button = New-Object MaterialSkin.Controls.MaterialButton
    $button.Text = $Text
    $button.Width = $Width
    $button.Height = 38
    $button.Type = if ($Primary) { [MaterialSkin.Controls.MaterialButton+MaterialButtonType]::Contained } else { [MaterialSkin.Controls.MaterialButton+MaterialButtonType]::Outlined }
    $button.HighEmphasis = [bool]$Primary
    $button.UseAccentColor = [bool]$Primary
    $button.Cursor = [System.Windows.Forms.Cursors]::Hand
    return $button
}

function Add-DefenderProcessManagerGridColumn {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][System.Windows.Forms.DataGridView]$Grid,
        [Parameter(Mandatory = $true)][string]$Name,
        [Parameter(Mandatory = $true)][string]$Header,
        [Parameter(Mandatory = $true)][int]$Width,
        [switch]$CheckBox
    )

    $column = if ($CheckBox) { New-Object System.Windows.Forms.DataGridViewCheckBoxColumn } else { New-Object System.Windows.Forms.DataGridViewTextBoxColumn }
    $column.Name = $Name
    $column.HeaderText = $Header
    $column.Width = $Width
    $column.SortMode = [System.Windows.Forms.DataGridViewColumnSortMode]::NotSortable
    [void]$Grid.Columns.Add($column)
}

function ConvertTo-DefenderProcessManagerNameSearchKeyword {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][ValidateNotNullOrEmpty()][string]$Keyword)

    $name = [IO.Path]::GetFileName($Keyword.Trim())
    if ([string]::IsNullOrWhiteSpace($name)) { return $Keyword.Trim() }
    if ([string]::Equals([IO.Path]::GetExtension($name), '.exe', [StringComparison]::OrdinalIgnoreCase)) {
        $baseName = [IO.Path]::GetFileNameWithoutExtension($name)
        if (-not [string]::IsNullOrWhiteSpace($baseName)) { return $baseName }
    }
    return $name
}

function Add-DefenderProcessManagerResultRow {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][System.Windows.Forms.DataGridView]$Grid,
        [Parameter(Mandatory = $true)][object]$Process,
        [Parameter(Mandatory = $true)][string]$StatusText,
        [switch]$ResourceResult
    )

    $children = if ($Process.ChildProcessIds.Count -gt 0) { $Process.ChildProcessIds -join ', ' } else { '—' }
    $rowIndex = $Grid.Rows.Add($false, $Process.Name, $Process.ProcessId, $children, ('{0:N1}%' -f $Process.CpuPercent), ('{0:N2}%' -f $Process.MemoryPercent), $StatusText)
    $row = $Grid.Rows[$rowIndex]
    $row.Tag = $Process
    $row.Cells[3].ToolTipText = $children
    if ($ResourceResult) { $row.Cells[6].ToolTipText = $StatusText }
    if (-not [string]::IsNullOrWhiteSpace([string]$Process.ProtectionReason)) {
        $row.Cells[0].ReadOnly = $true
        $row.DefaultCellStyle.ForeColor = [System.Drawing.SystemColors]::GrayText
        $row.Cells[0].ToolTipText = [string]$Process.ProtectionReason
        if ($ResourceResult) { $row.Cells[6].ToolTipText = "$StatusText`n$($Process.ProtectionReason)" }
    }
}

function Show-DefenderCandidateGroupReviewDialog {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][System.Windows.Forms.IWin32Window]$Owner,
        [Parameter(Mandatory = $true)][object]$Group,
        [Parameter(Mandatory = $true)][object[]]$SelectedCandidates,
        [Parameter(Mandatory = $true)][bool]$CanRemediate
    )

    $dialog = New-Object AntiDefender.UI.AntiDefenderMaterialForm
    $dialog.Text = '异常应用处置确认'
    $dialog.StartPosition = 'CenterParent'
    $dialog.FormBorderStyle = [System.Windows.Forms.FormBorderStyle]::FixedDialog
    $dialog.MaximizeBox = $false
    $dialog.MinimizeBox = $false
    $dialog.ShowInTaskbar = $false
    $dialog.ClientSize = [System.Drawing.Size]::new(620, 430)
    $label = New-Object MaterialSkin.Controls.MaterialLabel
    $label.Location = [System.Drawing.Point]::new(16, 14)
    $label.Size = [System.Drawing.Size]::new(588, 96)
    $candidateSummary = @($SelectedCandidates | ForEach-Object { 'PID {0} {1} [{2}]' -f $_.ProcessId, $_.Name, $_.SignatureStatus }) -join '；'
    $previewSummary = if ($Group.DirectoryPreview) { '预览 {0} 个文件、{1} 个目录，共 {2:N0} 字节。' -f $Group.DirectoryPreview.FileCount, $Group.DirectoryPreview.DirectoryCount, $Group.DirectoryPreview.TotalBytes } else { [string]$Group.PreviewMessage }
    $label.Text = "父目录：$($Group.ParentDirectory)`n候选：$candidateSummary`n$previewSummary 清单：$($Group.ManifestPath)`n仅移除下方勾选的持久化引用。整目录删除默认关闭；默认按钮为否。"
    $label.FontType = [MaterialSkin.MaterialSkinManager+fontType]::Body1
    $dialog.Controls.Add($label)
    $list = New-Object System.Windows.Forms.CheckedListBox
    $list.Location = [System.Drawing.Point]::new(16, 122)
    $list.Size = [System.Drawing.Size]::new(588, 225)
    $list.CheckOnClick = $true
    foreach ($entry in $Group.References) {
        if ([int]$entry.CandidateProcessId -notin @($SelectedCandidates | ForEach-Object { [int]$_.ProcessId })) { continue }
        $reference = $entry.Reference
        $shortLocation = [string]$reference.Location
        if ($shortLocation.Length -gt 110) { $shortLocation = $shortLocation.Substring(0, 107) + '...' }
        [void]$list.Items.Add(("持久化引用（PID {0}）：{1} - {2}" -f $entry.CandidateProcessId, $reference.Kind, $shortLocation), $false)
    }
    $dialog.Controls.Add($list)
    $deleteDirectory = New-Object System.Windows.Forms.CheckBox
    $deleteDirectory.Location = [System.Drawing.Point]::new(18, 354)
    $deleteDirectory.Size = [System.Drawing.Size]::new(580, 26)
    $deleteDirectory.Text = '成功结束该目录组内全部异常候选后，删除整个父目录（普通删除）'
    $deleteDirectory.Checked = $false
    $selectedIds = [System.Collections.Generic.HashSet[int]]::new()
    foreach ($candidate in $SelectedCandidates) { [void]$selectedIds.Add([int]$candidate.ProcessId) }
    $groupIds = [System.Collections.Generic.HashSet[int]]::new()
    foreach ($candidate in $Group.Candidates) { [void]$groupIds.Add([int]$candidate.ProcessId) }
    $allGroupCandidatesSelected = $groupIds.Count -gt 0 -and $groupIds.SetEquals($selectedIds)
    $deleteDirectory.Enabled = $CanRemediate -and $Group.PreviewStatus -eq 'Ready' -and -not $Group.DirectoryPreview.IsProtected -and $allGroupCandidatesSelected
    if (-not $allGroupCandidatesSelected) { $deleteDirectory.Text += '（需先全选该目录组异常候选）' }
    $dialog.Controls.Add($deleteDirectory)
    $yes = New-DefenderProcessManagerButton -Text '确认处置' -Width 112 -Primary
    $yes.Location = [System.Drawing.Point]::new(284, 386)
    $yes.DialogResult = [System.Windows.Forms.DialogResult]::Yes
    $yes.Enabled = $CanRemediate
    $dialog.Controls.Add($yes)
    $no = New-DefenderProcessManagerButton -Text '返回' -Width 100
    $no.Location = [System.Drawing.Point]::new(404, 386)
    $no.DialogResult = [System.Windows.Forms.DialogResult]::No
    $dialog.Controls.Add($no)
    $cancel = New-DefenderProcessManagerButton -Text '取消后续' -Width 96
    $cancel.Location = [System.Drawing.Point]::new(512, 386)
    $cancel.DialogResult = [System.Windows.Forms.DialogResult]::Cancel
    $dialog.Controls.Add($cancel)
    $dialog.AcceptButton = $no
    $dialog.CancelButton = $cancel
    $dialog.add_Shown({ [void]$no.Focus() })
    try {
        $dialogResult = $dialog.ShowDialog($Owner)
        $selectedReferences = @()
        for ($index = 0; $index -lt $list.Items.Count; $index++) {
            if (-not $list.GetItemChecked($index)) { continue }
            $referenceEntries = @($Group.References | Where-Object { [int]$_.CandidateProcessId -in @($SelectedCandidates | ForEach-Object { [int]$_.ProcessId }) })
            if ($index -lt $referenceEntries.Count) { $selectedReferences += $referenceEntries[$index] }
        }
        return [pscustomobject]@{ Decision = [string]$dialogResult; Confirmed = ($dialogResult -eq [System.Windows.Forms.DialogResult]::Yes); SelectedReferences = $selectedReferences; DeleteParentDirectory = [bool]$deleteDirectory.Checked }
    }
    finally { $dialog.Dispose() }
}

function Show-DefenderProcessManagementDialog {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][System.Windows.Forms.IWin32Window]$Owner,
        [Parameter(Mandatory = $true)][string]$ToolRoot
    )

    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -AssemblyName System.Drawing
    $state = [pscustomobject]@{
        Results = [System.Collections.Generic.List[object]]::new()
        ExceptionCheckResults = [System.Collections.Generic.List[object]]::new()
        SearchTask = $null
        ProcessNameKeyword = ''
        SearchSnapshot = @()
        SearchCancellation = $null
        ScanPowerShell = $null
        ScanRunspace = $null
        ScanAsync = $null
        ScanCancelFile = $null
        CandidateGroups = @()
        AnomalyRows = @()
        ScanCancelled = $false
        IsElevated = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    }
    $form = New-Object AntiDefender.UI.AntiDefenderMaterialForm
    $form.Text = '解除占用'
    $form.StartPosition = 'CenterParent'
    $form.MaximizeBox = $false
    $form.MinimizeBox = $false
    $form.ShowInTaskbar = $false
    $form.FormBorderStyle = [System.Windows.Forms.FormBorderStyle]::FixedDialog

    $screen = [System.Windows.Forms.Screen]::FromControl($Owner)
    $workingArea = if ($screen) { $screen.WorkingArea } else { [System.Drawing.Rectangle]::new(0, 0, 1280, 800) }
    $formWidth = [AntiDefender.UI.AntiDefenderMaterialDialog]::ClampDialogWidth(860, $workingArea.Width)
    $maximumFormHeight = [AntiDefender.UI.AntiDefenderMaterialDialog]::GetMaximumDialogHeight($workingArea.Height)
    $formHeight = [math]::Min($maximumFormHeight, 399)
    $formHeight = [math]::Max([math]::Min(340, $maximumFormHeight), $formHeight)
    $form.ClientSize = [System.Drawing.Size]::new($formWidth, $formHeight)
    $surfaceColor = [AntiDefender.UI.AntiDefenderTheme]::Surface
    $textColor = [AntiDefender.UI.AntiDefenderTheme]::Text

    $card = New-Object MaterialSkin.Controls.MaterialCard
    $card.Location = [System.Drawing.Point]::new(12, 64)
    $card.Size = [System.Drawing.Size]::new(($formWidth - 24), ($formHeight - 76))
    $card.Depth = 1
    $card.BackColor = $surfaceColor
    $form.Controls.Add($card)

    $keywordLabel = New-Object MaterialSkin.Controls.MaterialLabel
    $keywordLabel.Text = '进程/资源关键字'
    $keywordLabel.Location = [System.Drawing.Point]::new(16, 12)
    $keywordLabel.Size = [System.Drawing.Size]::new(140, 28)
    $keywordLabel.FontType = [MaterialSkin.MaterialSkinManager+fontType]::Body1
    $card.Controls.Add($keywordLabel)

    $keywordBox = New-Object System.Windows.Forms.TextBox
    $keywordBox.Location = [System.Drawing.Point]::new(156, 11)
    $keywordBox.Size = [System.Drawing.Size]::new(($card.Width - 310), 30)
    $keywordBox.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 10)
    $keywordBox.BorderStyle = [System.Windows.Forms.BorderStyle]::FixedSingle
    $keywordBox.BackColor = $surfaceColor
    $keywordBox.ForeColor = $textColor
    $card.Controls.Add($keywordBox)

    $searchButton = New-DefenderProcessManagerButton -Text '搜索' -Width 100
    $searchButton.Location = [System.Drawing.Point]::new(($card.Width - 136), 8)
    $card.Controls.Add($searchButton)

    $hintLabel = New-Object MaterialSkin.Controls.MaterialLabel
    $hintLabel.Text = '可搜索进程名称或资源路径。异常扫描在后台采样 15 秒并核验签名；结果选择后可检查持久化项。低权限仅显示结果。'
    $hintLabel.Location = [System.Drawing.Point]::new(16, 46)
    $hintLabel.Size = [System.Drawing.Size]::new(($card.Width - 32), 34)
    $hintLabel.FontType = [MaterialSkin.MaterialSkinManager+fontType]::Caption
    $hintLabel.HighEmphasis = $true
    $card.Controls.Add($hintLabel)

    $grid = New-Object System.Windows.Forms.DataGridView
    $grid.Location = [System.Drawing.Point]::new(16, 84)
    $grid.Size = [System.Drawing.Size]::new(($card.Width - 32), ($card.Height - 146))
    $grid.AllowUserToAddRows = $false
    $grid.AllowUserToDeleteRows = $false
    $grid.AllowUserToResizeRows = $false
    $grid.AutoGenerateColumns = $false
    $grid.BackgroundColor = $surfaceColor
    $grid.BorderStyle = [System.Windows.Forms.BorderStyle]::None
    $grid.CellBorderStyle = [System.Windows.Forms.DataGridViewCellBorderStyle]::SingleHorizontal
    $grid.ColumnHeadersHeight = 34
    $grid.EnableHeadersVisualStyles = $false
    $grid.MultiSelect = $true
    $grid.ReadOnly = $false
    $grid.RowHeadersVisible = $false
    $grid.RowTemplate.Height = 34
    $grid.SelectionMode = [System.Windows.Forms.DataGridViewSelectionMode]::FullRowSelect
    $grid.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 9)
    $grid.DefaultCellStyle.BackColor = $surfaceColor
    $grid.DefaultCellStyle.ForeColor = $textColor
    $grid.DefaultCellStyle.SelectionBackColor = [AntiDefender.UI.AntiDefenderTheme]::Primary
    $grid.DefaultCellStyle.SelectionForeColor = [System.Drawing.Color]::White
    $grid.ColumnHeadersDefaultCellStyle.BackColor = [AntiDefender.UI.AntiDefenderTheme]::Primary
    $grid.ColumnHeadersDefaultCellStyle.ForeColor = [System.Drawing.Color]::White
    $grid.ColumnHeadersDefaultCellStyle.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 9, [System.Drawing.FontStyle]::Bold)
    Add-DefenderProcessManagerGridColumn -Grid $grid -Name 'Selected' -Header '选择' -Width 52 -CheckBox
    Add-DefenderProcessManagerGridColumn -Grid $grid -Name 'ProcessName' -Header '进程名称' -Width 160
    Add-DefenderProcessManagerGridColumn -Grid $grid -Name 'ProcessId' -Header 'PID' -Width 74
    Add-DefenderProcessManagerGridColumn -Grid $grid -Name 'ChildProcessIds' -Header '子进程 PID' -Width 200
    Add-DefenderProcessManagerGridColumn -Grid $grid -Name 'CpuPercent' -Header 'CPU 占用' -Width 92
    Add-DefenderProcessManagerGridColumn -Grid $grid -Name 'MemoryPercent' -Header '内存占用' -Width 92
    Add-DefenderProcessManagerGridColumn -Grid $grid -Name 'Protection' -Header '状态' -Width 170
    $grid.AutoSizeColumnsMode = [System.Windows.Forms.DataGridViewAutoSizeColumnsMode]::Fill
    $form.AcceptButton = $searchButton
    $card.Controls.Add($grid)

    $statusLabel = New-Object MaterialSkin.Controls.MaterialLabel
    $statusLabel.Location = [System.Drawing.Point]::new(16, ($card.Height - 53))
    $statusLabel.Size = [System.Drawing.Size]::new(($card.Width - 450), 30)
    $statusLabel.FontType = [MaterialSkin.MaterialSkinManager+fontType]::Caption
    $statusLabel.Text = '输入进程名称或资源名称关键字，再点击搜索。CPU 百分比按逻辑处理器总量归一化。'
    $card.Controls.Add($statusLabel)
    $resultToolTip = New-Object System.Windows.Forms.ToolTip
    $backendModule = $script:ProcessManagementBackendModule
    $uiModule = $ExecutionContext.SessionState.Module
    $searchTimer = New-Object System.Windows.Forms.Timer
    $searchTimer.Interval = 100
    $scanTimer = New-Object System.Windows.Forms.Timer
    $scanTimer.Interval = 250

    $endButton = New-DefenderProcessManagerButton -Text '结束所有' -Width 98 -Primary
    $endButton.Location = [System.Drawing.Point]::new(($card.Width - 424), ($card.Height - 57))
    $card.Controls.Add($endButton)
    $exceptionButton = New-DefenderProcessManagerButton -Text '处置所选' -Width 98
    $exceptionButton.Location = [System.Drawing.Point]::new(($card.Width - 320), ($card.Height - 57))
    $exceptionButton.Enabled = $state.IsElevated
    $card.Controls.Add($exceptionButton)
    $scanButton = New-DefenderProcessManagerButton -Text '异常扫描' -Width 98
    $scanButton.Location = [System.Drawing.Point]::new(($card.Width - 216), ($card.Height - 57))
    $card.Controls.Add($scanButton)
    $cancelButton = New-DefenderProcessManagerButton -Text '取消' -Width 100
    $cancelButton.Location = [System.Drawing.Point]::new(($card.Width - 112), ($card.Height - 57))
    $cancelButton.DialogResult = [System.Windows.Forms.DialogResult]::Cancel
    $card.Controls.Add($cancelButton)
    $form.CancelButton = $cancelButton

    $resizeDialogForRows = {
        param([int]$rowCount)
        $visibleRows = [math]::Max(3, [math]::Min(12, $rowCount))
        $desiredHeight = 263 + (34 * $visibleRows)
        $newHeight = [math]::Min($maximumFormHeight, [math]::Max([math]::Min(340, $maximumFormHeight), $desiredHeight))
        $form.ClientSize = [System.Drawing.Size]::new($formWidth, $newHeight)
        $card.Size = [System.Drawing.Size]::new(($formWidth - 24), ($newHeight - 76))
        $keywordBox.Width = $card.Width - 310
        $searchButton.Left = $card.Width - 136
        $hintLabel.Width = $card.Width - 32
        $grid.Width = $card.Width - 32
        $grid.Height = [math]::Max(80, $card.Height - 146)
        $statusLabel.Top = $card.Height - 53
        $statusLabel.Width = $card.Width - 450
        $endButton.Left = $card.Width - 424
        $endButton.Top = $card.Height - 57
        $exceptionButton.Left = $card.Width - 320
        $exceptionButton.Top = $card.Height - 57
        $scanButton.Left = $card.Width - 216
        $scanButton.Top = $card.Height - 57
        $cancelButton.Left = $card.Width - 112
        $cancelButton.Top = $card.Height - 57
    }.GetNewClosure()
    & $resizeDialogForRows 0

    $searchAction = {
        $keyword = $keywordBox.Text.Trim()
        $grid.Rows.Clear()
        if ([string]::IsNullOrWhiteSpace($keyword)) {
            $statusLabel.Text = '请输入进程名称或资源名称关键字。'
            return
        }
        $searchButton.Enabled = $false
        $statusLabel.Text = '正在采样进程并扫描已打开的文件和目录…'
        $form.Refresh()
        $state.SearchSnapshot = @()
        $snapshotReady = $false
        try {
            $state.SearchSnapshot = @(& $backendModule {
                param($moduleToolRoot)
                Get-DefenderProcessManagementSnapshot -ToolRoot $moduleToolRoot
            } $ToolRoot)
            $snapshotReady = $true
            $state.ProcessNameKeyword = & $uiModule {
                param($searchKeyword)
                ConvertTo-DefenderProcessManagerNameSearchKeyword -Keyword $searchKeyword
            } $keyword
            $processMatches = @($state.SearchSnapshot | Where-Object { $_.Name.IndexOf($state.ProcessNameKeyword, [StringComparison]::OrdinalIgnoreCase) -ge 0 })
            foreach ($process in $processMatches) {
                & $uiModule {
                    param($targetGrid, $targetProcess, $statusText)
                    Add-DefenderProcessManagerResultRow -Grid $targetGrid -Process $targetProcess -StatusText $statusText
                } $grid $process ([string]$process.ProtectionReason)
            }
            & $resizeDialogForRows $processMatches.Count
            $statusLabel.Text = '进程名命中 {0} 项，继续扫描资源路径…' -f $processMatches.Count
            $state.SearchCancellation = [System.Threading.CancellationTokenSource]::new()
            $state.SearchTask = & $backendModule {
                param($moduleToolRoot, $searchKeyword, $cancellationToken)
                Start-DefenderOpenFileResourceSearch -Keyword $searchKeyword -CancellationToken $cancellationToken
            } $ToolRoot $keyword $state.SearchCancellation.Token
            $searchTimer.Start()
        }
        catch {
            $searchError = $_.Exception.Message
            if ($null -ne $state.SearchCancellation) {
                $state.SearchCancellation.Dispose()
                $state.SearchCancellation = $null
            }
            $searchButton.Enabled = $true
            if ($snapshotReady) {
                $processMatches = @($state.SearchSnapshot | Where-Object { $_.Name.IndexOf($state.ProcessNameKeyword, [StringComparison]::OrdinalIgnoreCase) -ge 0 })
                $statusLabel.Text = '进程名命中 {0} 项；资源搜索未能启动：{1}' -f $processMatches.Count, $searchError
            }
            else {
                $statusLabel.Text = '读取进程失败：' + $searchError
            }
        }
    }.GetNewClosure()
    $searchButton.add_Click($searchAction)

    $searchCompletedAction = {
        if ($null -eq $state.SearchTask -or -not $state.SearchTask.IsCompleted) { return }
        $searchTimer.Stop()
        $searchButton.Enabled = $true
        if ($null -ne $state.SearchCancellation) {
            $state.SearchCancellation.Dispose()
            $state.SearchCancellation = $null
        }

        $processMatches = @($state.SearchSnapshot | Where-Object { $_.Name.IndexOf($state.ProcessNameKeyword, [StringComparison]::OrdinalIgnoreCase) -ge 0 })

        $resourceMatches = @()
        $resourceError = ''
        try {
            if ($state.SearchTask.IsFaulted) { throw $state.SearchTask.Exception.GetBaseException() }
            $resourceMatches = @($state.SearchTask.GetAwaiter().GetResult())
        }
        catch { $resourceError = $_.Exception.Message }

        $processById = @{}
        foreach ($process in $state.SearchSnapshot) { $processById[[int]$process.ProcessId] = $process }
        $displayedResourceCount = 0
        foreach ($resource in $resourceMatches) {
            $processId = [int]$resource['ProcessId']
            if (-not $processById.ContainsKey($processId)) { continue }
            & $uiModule {
                param($targetGrid, $targetProcess, $statusText)
                Add-DefenderProcessManagerResultRow -Grid $targetGrid -Process $targetProcess -StatusText $statusText -ResourceResult
            } $grid $processById[$processId] ([string]$resource['ResourcePath'])
            $displayedResourceCount++
        }

        $rowCount = $processMatches.Count + $displayedResourceCount
        & $resizeDialogForRows $rowCount
        if (-not [string]::IsNullOrWhiteSpace($resourceError)) {
            $statusLabel.Text = '进程名命中 {0} 项；资源扫描失败：{1}' -f $processMatches.Count, $resourceError
        }
        elseif ($rowCount -eq 0) {
            $statusLabel.Text = '没有匹配的进程或已打开的资源。'
        }
        else {
            $statusLabel.Text = '进程名命中 {0} 项，资源路径命中 {1} 项；可勾选多项。' -f $processMatches.Count, $displayedResourceCount
        }
        $state.SearchTask = $null
    }.GetNewClosure()
    $searchTimer.add_Tick($searchCompletedAction)
    $scanAction = {
        if ($null -ne $state.ScanAsync) {
            try { Set-Content -LiteralPath $state.ScanCancelFile -Value 'cancel' -Force -ErrorAction SilentlyContinue } catch { }
            $statusLabel.Text = '正在取消异常扫描并安全收尾…'
            return
        }
        if ($state.ScanRunspace) { $state.ScanRunspace.Dispose(); $state.ScanRunspace = $null }
        $state.CandidateGroups = @()
        $state.AnomalyRows = @()
        $state.ScanCancelled = $false
        $grid.Rows.Clear()
        $cancelDirectory = Join-Path $ToolRoot ('reports\' + (Get-Date -Format 'yyyyMMdd'))
        $state.ScanCancelFile = Join-Path $cancelDirectory ('ExceptionCheckCancel{0}.flag' -f (Get-Date -Format 'yyyyMMddHHmmssfff'))
        $scanModules = Join-Path $ToolRoot 'scripts\modules'
        try {
            [void](New-Item -ItemType Directory -Path $cancelDirectory -Force)
            $state.ScanRunspace = [runspacefactory]::CreateRunspace()
            $state.ScanRunspace.ApartmentState = [System.Threading.ApartmentState]::STA
            $state.ScanRunspace.ThreadOptions = [System.Management.Automation.Runspaces.PSThreadOptions]::ReuseThread
            $state.ScanRunspace.Open()
            $state.ScanPowerShell = [powershell]::Create()
            $state.ScanPowerShell.Runspace = $state.ScanRunspace
            [void]$state.ScanPowerShell.AddScript({
                param($modulesPath, $toolRoot, $cancelFile)
                Import-Module -Name (Join-Path $modulesPath 'Logging.psm1') -Force -ErrorAction Stop
                Import-Module -Name (Join-Path $modulesPath 'Common.psm1') -Force -ErrorAction Stop
                Import-Module -Name (Join-Path $modulesPath 'ReportWriter.psm1') -Force -ErrorAction Stop
                Import-Module -Name (Join-Path $modulesPath 'HighResourceProcessCheck.psm1') -Force -ErrorAction Stop
                $candidates = @(Start-DefenderHighResourceCandidateScan -CancelFile $cancelFile)
                $preview = Get-DefenderHighResourceCandidateGroupPreviews -Candidates $candidates -ToolRoot $toolRoot
                $physicalMemoryBytes = [int64](Get-CimInstance -ClassName Win32_ComputerSystem -ErrorAction Stop).TotalPhysicalMemory
                [pscustomobject]@{ Candidates = $candidates; Preview = $preview; PhysicalMemoryBytes = $physicalMemoryBytes; Cancelled = [bool]$preview.Cancelled }
            }.GetNewClosure())
            [void]$state.ScanPowerShell.AddArgument($scanModules)
            [void]$state.ScanPowerShell.AddArgument($ToolRoot)
            [void]$state.ScanPowerShell.AddArgument($state.ScanCancelFile)
            $state.ScanAsync = $state.ScanPowerShell.BeginInvoke()
            $scanButton.Text = '取消扫描'
            $statusLabel.Text = '正在后台采样 CPU/内存并核验数字签名（约 15 秒）…'
            $endButton.Enabled = $false
            $exceptionButton.Enabled = $false
            $searchButton.Enabled = $false
            $scanTimer.Start()
        }
        catch {
            $statusLabel.Text = '无法启动异常扫描：' + $_.Exception.Message
            if ($state.ScanPowerShell) { $state.ScanPowerShell.Dispose(); $state.ScanPowerShell = $null }
            if ($state.ScanRunspace) { $state.ScanRunspace.Dispose(); $state.ScanRunspace = $null }
            $state.ScanAsync = $null
            $scanButton.Text = '异常扫描'
        }
    }.GetNewClosure()
    $scanButton.add_Click($scanAction)

    $scanCompletedAction = {
        if ($null -eq $state.ScanAsync -or -not $state.ScanAsync.IsCompleted) { return }
        $scanTimer.Stop()
        $scanButton.Enabled = $true
        $scanButton.Text = '异常扫描'
        $endButton.Enabled = $true
        $exceptionButton.Enabled = $state.IsElevated
        $searchButton.Enabled = $true
        try {
            $output = @($state.ScanPowerShell.EndInvoke($state.ScanAsync))
            if ($state.ScanPowerShell.Streams.Error.Count -gt 0) { throw $state.ScanPowerShell.Streams.Error[0].ToString() }
            $scanResult = $output | Where-Object { $_.PSObject.Properties['Preview'] } | Select-Object -Last 1
            if ($null -eq $scanResult) { throw '扫描没有返回结果。' }
            $state.CandidateGroups = @($scanResult.Preview.Groups)
            $state.AnomalyRows = @()
            $state.ScanCancelled = [bool]$scanResult.Cancelled
            foreach ($group in $state.CandidateGroups) {
                foreach ($candidate in $group.Candidates) {
                    $wrapper = [pscustomobject]@{
                        Mode = 'Anomaly'
                        Name = [string]$candidate.Name
                        ProcessId = [int]$candidate.ProcessId
                        ChildProcessIds = @()
                        CpuPercent = [double]$candidate.CpuPercent
                        MemoryPercent = if ($scanResult.PhysicalMemoryBytes -gt 0) { [math]::Round(($candidate.PrivateBytes / $scanResult.PhysicalMemoryBytes) * 100, 2) } else { 0 }
                        ProtectionReason = ('签名异常：{0}；私有内存 {1:N0} MB；{2}' -f $candidate.SignatureStatus, ($candidate.PrivateBytes / 1MB), $candidate.ImagePath)
                        Candidate = $candidate
                        Group = $group
                    }
                    $state.AnomalyRows += $wrapper
                    & $uiModule {
                        param($targetGrid, $targetProcess, $statusText)
                        Add-DefenderProcessManagerResultRow -Grid $targetGrid -Process $targetProcess -StatusText $statusText -ResourceResult
                    } $grid $wrapper ([string]$wrapper.ProtectionReason)
                    $grid.Rows[$grid.Rows.Count - 1].Cells[0].ReadOnly = (-not $state.IsElevated -or $state.ScanCancelled)
                    $grid.Rows[$grid.Rows.Count - 1].Cells[6].ToolTipText = "路径：$($candidate.ImagePath)`n签名：$($candidate.SignatureStatus) - $($candidate.SignatureMessage)`n父目录：$($group.ParentDirectory)`n预览：$($group.PreviewStatus) $($group.PreviewMessage)"
                }
            }
            & $resizeDialogForRows ($grid.Rows.Count)
            $statusLabel.Text = if ($state.ScanCancelled) { '扫描已取消；本次候选仅供查看，请重新扫描后再处置。' } elseif (-not $state.IsElevated) { '扫描完成：当前为只读权限，异常候选可查看但不能处置。' } elseif ($state.AnomalyRows.Count -eq 0) { '扫描完成：未发现资源占用高且签名异常的进程。' } else { '扫描完成：发现 {0} 个异常候选；勾选后点“处置所选”。' -f $state.AnomalyRows.Count }
        }
        catch { $statusLabel.Text = '异常扫描失败：' + $_.Exception.Message }
        finally {
            $state.ScanAsync = $null
            if ($state.ScanPowerShell) { $state.ScanPowerShell.Dispose(); $state.ScanPowerShell = $null }
            Remove-Item -LiteralPath $state.ScanCancelFile -Force -ErrorAction SilentlyContinue
            $state.ScanCancelFile = $null
        }
    }.GetNewClosure()
    $scanTimer.add_Tick($scanCompletedAction)

    $exceptionAction = {
        [void]$grid.EndEdit()
        if (-not $state.IsElevated) { $statusLabel.Text = '当前权限仅支持查看异常候选。'; return }
        if ($state.ScanCancelled) { $statusLabel.Text = '本次扫描已取消，请重新扫描后再处置。'; return }
        $selectedRows = @($grid.Rows | Where-Object { [bool]$_.Cells[0].Value -and $_.Tag -and $_.Tag.PSObject.Properties['Mode'] -and $_.Tag.Mode -eq 'Anomaly' })
        if ($selectedRows.Count -eq 0) { $statusLabel.Text = '请先勾选要处置的异常候选。'; return }
        $byGroup = @($selectedRows | Group-Object { $_.Tag.Group.DirectoryKey })
        foreach ($rowGroup in $byGroup) {
            $group = $rowGroup.Group[0].Tag.Group
            $selectedCandidates = @($rowGroup.Group | ForEach-Object { $_.Tag.Candidate })
            $review = Show-DefenderCandidateGroupReviewDialog -Owner $form -Group $group -SelectedCandidates $selectedCandidates -CanRemediate $state.IsElevated
            if ($review.Decision -eq [string][System.Windows.Forms.DialogResult]::Cancel) { break }
            if (-not $review.Confirmed) { continue }
            $endButton.Enabled = $false
            $exceptionButton.Enabled = $false
            $scanButton.Enabled = $false
            $statusLabel.Text = '正在复核进程身份并执行所选处置…'
            $form.Refresh()
            $worker = $null
            try {
                $runspace = $state.ScanRunspace
                if ($null -eq $runspace) { throw '异常扫描会话已结束，请重新扫描后再处置。' }
                $worker = [powershell]::Create()
                $worker.Runspace = $runspace
                [void]$worker.AddScript({ param($targetGroup, $candidates, $references, $deleteFolder, $root) Invoke-DefenderHighResourceCandidateGroupRemediation -Group $targetGroup -SelectedCandidates $candidates -SelectedReferences $references -DeleteParentDirectory $deleteFolder -ToolRoot $root })
                [void]$worker.AddArgument($group)
                [void]$worker.AddArgument($selectedCandidates)
                [void]$worker.AddArgument(@($review.SelectedReferences))
                [void]$worker.AddArgument([bool]$review.DeleteParentDirectory)
                [void]$worker.AddArgument($ToolRoot)
                $actions = @($worker.Invoke())
                if ($worker.Streams.Error.Count -gt 0) { throw $worker.Streams.Error[0].ToString() }
                foreach ($action in $actions) { $state.ExceptionCheckResults.Add($action) }
                foreach ($row in $rowGroup.Group) {
                    $row.Cells[6].Value = '处置完成：' + ($actions | ForEach-Object Message | Where-Object { $_ } | Select-Object -Last 1)
                    $row.Cells[0].Value = $false
                    $row.Cells[0].ReadOnly = $true
                }
                $statusLabel.Text = '异常候选处置已完成；请检查各项执行结果。'
            }
            catch { $statusLabel.Text = '异常候选处置失败：' + $_.Exception.Message }
            finally {
                if ($worker) { $worker.Dispose() }
                $endButton.Enabled = $true
                $exceptionButton.Enabled = $true
                $scanButton.Enabled = $true
            }
        }
    }.GetNewClosure()
    $exceptionButton.add_Click($exceptionAction)

    $endAction = {
        [void]$grid.EndEdit()
        $selected = @($grid.Rows | Where-Object { [bool]$_.Cells[0].Value -and $null -ne $_.Tag -and -not $_.Tag.PSObject.Properties['Mode'] } | ForEach-Object { $_.Tag })
        if ($selected.Count -eq 0) {
            $statusLabel.Text = '请先勾选要结束的进程。'
            return
        }
        $endButton.Enabled = $false
        $searchButton.Enabled = $false
        $statusLabel.Text = '正在结束所选进程树…'
        $form.Refresh()
        try {
            $outcome = & $backendModule {
                param($selectedProcesses, $moduleToolRoot)
                Stop-DefenderProcessTree -SelectedProcesses $selectedProcesses -ToolRoot $moduleToolRoot
            } $selected $ToolRoot
            foreach ($result in $outcome.Results) { $state.Results.Add($result) }
            foreach ($row in $grid.Rows) {
                if ($null -eq $row.Tag) { continue }
                $processResult = @($outcome.Results | Where-Object { [int]$_.ProcessId -eq [int]$row.Tag.ProcessId } | Select-Object -First 1)
                if ($processResult.Count -eq 0) { continue }
                $resultText = '{0}: {1}' -f $processResult[0].Status, $processResult[0].Message
                $row.Cells[6].Value = $resultText
                $row.Cells[6].ToolTipText = 'PID {0}: {1}' -f $processResult[0].ProcessId, $processResult[0].Message
                $row.Cells[0].Value = $false
                $row.Cells[0].ReadOnly = $true
            }
            $summary = '已结束 {0} 个进程；{1} 项未结束或已退出。' -f $outcome.StoppedCount, $outcome.FailedCount
            $statusLabel.Text = $summary
            $details = @($outcome.Results | ForEach-Object { 'PID {0} {1}: {2}' -f $_.ProcessId, $_.Status, $_.Message }) -join [Environment]::NewLine
            $resultToolTip.SetToolTip($statusLabel, $details)
        }
        catch {
            $statusLabel.Text = '解除占用失败：' + $_.Exception.Message
        }
        finally {
            $endButton.Enabled = $true
            $searchButton.Enabled = $true
        }
    }.GetNewClosure()
    $endButton.add_Click($endAction)

    try { [void]$form.ShowDialog($Owner) }
    finally {
        $searchTimer.Stop()
        $searchTimer.Dispose()
        $scanTimer.Stop()
        $scanTimer.Dispose()
        if ($null -ne $state.ScanCancelFile) { try { Set-Content -LiteralPath $state.ScanCancelFile -Value 'cancel' -Force -ErrorAction SilentlyContinue } catch { } }
        if ($state.ScanPowerShell) {
            try {
                if ($state.ScanAsync -and -not $state.ScanAsync.IsCompleted) { [void]$state.ScanAsync.AsyncWaitHandle.WaitOne() }
                if ($state.ScanAsync) { [void]$state.ScanPowerShell.EndInvoke($state.ScanAsync) }
            }
            catch { }
            $state.ScanPowerShell.Dispose()
        }
        if ($state.ScanRunspace) { $state.ScanRunspace.Dispose() }
        if ($state.ScanCancelFile) { Remove-Item -LiteralPath $state.ScanCancelFile -Force -ErrorAction SilentlyContinue }
        if ($null -ne $state.SearchCancellation) {
            try { $state.SearchCancellation.Cancel() } catch { }
            $state.SearchCancellation.Dispose()
            $state.SearchCancellation = $null
        }
        $resultToolTip.Dispose()
        $form.Dispose()
    }
    if ($state.Results.Count -gt 0) {
        return [pscustomobject]@{
            StoppedCount = @($state.Results | Where-Object Status -eq 'Stopped').Count
            Results = @($state.Results)
            ExceptionCheckResults = @($state.ExceptionCheckResults)
        }
    }
    if ($state.ExceptionCheckResults.Count -gt 0) { return [pscustomobject]@{ StoppedCount = 0; Results = @(); ExceptionCheckResults = @($state.ExceptionCheckResults) } }
    return $null
}

Export-ModuleMember -Function Show-DefenderProcessManagementDialog

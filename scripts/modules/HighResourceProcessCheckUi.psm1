Set-StrictMode -Version Latest

function Confirm-DefenderProcessRemediation {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][object[]]$Candidates,
        [Parameter(Mandatory = $true)][object[]]$References,
        [Parameter(Mandatory = $true)][object]$DirectoryPreview,
        [Parameter(Mandatory = $true)][string]$ManifestPath,
        [Parameter(Mandatory = $true)][string]$ToolRoot
    )

    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -AssemblyName System.Drawing

    $candidateLines = @($Candidates | ForEach-Object {
        ("PID {0}  {1}  CPU {2}%  私有内存 {3:N0} MB  签名 {4}`n{5}" -f $_.ProcessId, $_.Name, $_.CpuPercent, ($_.PrivateBytes / 1MB), $_.SignatureStatus, $_.ImagePath)
    }) -join "`n`n"
    $referenceLines = if ($References.Count -eq 0) { '无精确匹配的自启动/服务/计划任务引用。' } else {
        @($References | ForEach-Object {
            $note = if ($_.Kind -eq 'ScheduledTask' -and -not $_.AllActionsMatch) { '（含其他动作，仅报告不删除）' } else { '（确认后尝试移除）' }
            '{0}: {1} ({2}) {3}' -f $_.Kind, $_.Location, $_.Name, $note
        }) -join "`n"
    }
    $previewText = @(
        '检测到签名未签名或校验失败的高资源进程。',
        '',
        $candidateLines,
        '',
        ('将移除的精确引用：' + "`n" + $referenceLines),
        '',
        ('将递归删除整个直接父目录（包括其他文件和子目录）：' + "`n" + $DirectoryPreview.ParentDirectory),
        ('目录项目：{0} 个文件、{1} 个目录；总大小 {2:N0} 字节。' -f $DirectoryPreview.FileCount, $DirectoryPreview.DirectoryCount, $DirectoryPreview.TotalBytes),
        ('完整目录项目清单：' + $ManifestPath),
        '',
        '选择“是”后将先复核并结束以上进程，再移除精确匹配的自启动/服务/任务引用，最后普通删除该目录。普通删除不能保证文件内容不可恢复。',
        '“否”跳过此目录组；“取消”同时停止后续目录组。'
    ) -join "`n"

    try {
        if (-not ('AntiDefender.UI.AntiDefenderMaterialDialog' -as [type])) {
            $assemblyPath = Join-Path $ToolRoot 'runtimes\materialSkin\MaterialSkin.dll'
            $sourcePaths = @('AntiDefenderTheme.cs', 'AntiDefenderMaterialForm.cs', 'AntiDefenderMaterialDialog.cs') |
                ForEach-Object { Join-Path $ToolRoot (Join-Path 'scripts\native' $_) }
            $assembly = [Reflection.Assembly]::LoadFrom($assemblyPath)
            $references = @($assemblyPath, [System.Windows.Forms.Form].Assembly.Location, [System.Drawing.Font].Assembly.Location)
            Add-Type -Path $sourcePaths -ReferencedAssemblies $references -ErrorAction Stop
        }
        $brandIconPath = Join-Path $ToolRoot 'assets\AntiDefenderIcon.ico'
        if (Test-Path -LiteralPath $brandIconPath -PathType Leaf) {
            [AntiDefender.UI.AntiDefenderMaterialForm]::BrandIconPath = $brandIconPath
        }
        $choice = [AntiDefender.UI.AntiDefenderMaterialDialog]::ShowMessage(
            $null, '异常应用检查 - 确认处置', $previewText, 'Warning', 'YesNoCancel')
    }
    catch {
        Write-Warning ("主题确认弹窗加载失败，改用系统弹窗：{0}" -f $_.Exception.Message)
        $choice = [System.Windows.Forms.MessageBox]::Show(
            $previewText,
            '异常应用检查 - 确认处置',
            [System.Windows.Forms.MessageBoxButtons]::YesNoCancel,
            [System.Windows.Forms.MessageBoxIcon]::Warning,
            [System.Windows.Forms.MessageBoxDefaultButton]::Button2
        )
    }
    if ($choice -eq [System.Windows.Forms.DialogResult]::Yes) { return 'Yes' }
    if ($choice -eq [System.Windows.Forms.DialogResult]::Cancel) { return 'Cancel' }
    return 'No'
}

Export-ModuleMember -Function Confirm-DefenderProcessRemediation

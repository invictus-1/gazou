# Fills in a Save dialog of the given process, as a person would: the file name, then Save.
#   powershell -File save-dialog.ps1 <process id> <full path>
# The dialog belongs to the app's window. Its file name box and Save button are plain Windows
# controls, so they get the text and the click as window messages.
param([int]$ProcessId, [string]$Path)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -Namespace E2E -Name Win -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, string l);
[DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, System.Text.StringBuilder l);
'@
$A = [System.Windows.Automation.AutomationElement]
$C = [System.Windows.Automation.PropertyCondition]
$Scope = [System.Windows.Automation.TreeScope]
$end = (Get-Date).AddSeconds(15)
$dialog = $null
while (-not $dialog -and (Get-Date) -lt $end) {
  $dialog = $A::RootElement.FindAll($Scope::Children, (New-Object $C ($A::ProcessIdProperty, $ProcessId))) |
    ForEach-Object { $_.FindFirst($Scope::Children, (New-Object $C ($A::ClassNameProperty, '#32770'))) } |
    Where-Object { $_ } | Select-Object -First 1
  if (-not $dialog) { Start-Sleep -Milliseconds 200 }
}
if (-not $dialog) { 'no dialog'; exit 1 }
$find = { param($id, $class) $dialog.FindFirst($Scope::Descendants, (New-Object System.Windows.Automation.AndCondition(
  (New-Object $C ($A::AutomationIdProperty, $id)), (New-Object $C ($A::ClassNameProperty, $class))))) }
$name = & $find '1001' 'Edit'
$save = & $find '1' 'Button'
if (-not $name -or -not $save) { 'no file name box or Save button'; exit 1 }
# Typed letter by letter, as a person does. A text that is put into the box in one go can be seen there, but some versions
# of Windows still save under the name the dialog suggested. That one can also arrive a moment after the dialog can be
# seen and replace what was typed. So: typed again until it has stayed for a second.
$box = [IntPtr]$name.Current.NativeWindowHandle
function Write-Name {
  [void][E2E.Win]::SendMessage($box, 0x00B1, [IntPtr]::Zero, [IntPtr](-1))   # EM_SETSEL: all of it, so the first letter replaces it
  foreach ($c in $Path.ToCharArray()) { [void][E2E.Win]::SendMessage($box, 0x0102, [IntPtr][int]$c, [IntPtr]1) }   # WM_CHAR
}
$stayed = 0; $end = (Get-Date).AddSeconds(12)
while ($stayed -lt 10 -and (Get-Date) -lt $end) {
  $text = New-Object Text.StringBuilder 1000
  [void][E2E.Win]::SendMessage($box, 0x000D, [IntPtr]1000, $text)   # WM_GETTEXT
  if ($text.ToString() -ceq $Path) { $stayed++ } else { $stayed = 0; Write-Name }
  Start-Sleep -Milliseconds 100
}
if ($stayed -lt 10) { 'the file name does not stay in its box'; exit 1 }
[void][E2E.Win]::SendMessage([IntPtr]$save.Current.NativeWindowHandle, 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero)   # BM_CLICK
'saved'

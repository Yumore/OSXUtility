using System;
using System.Drawing;
using System.Windows.Forms;
using MaterialSkin;
using MaterialSkin.Controls;

namespace AntiDefender.UI
{
    public static class AntiDefenderMaterialDialog
    {
        private const int MinimumDialogWidth = 560;
        private const int MaximumDialogWidth = 720;
        private const int ScreenMargin = 32;

        public static int GetMaximumDialogWidth(int workAreaWidth)
        {
            return Math.Max(1, Math.Min(MaximumDialogWidth, workAreaWidth - ScreenMargin));
        }

        public static int ClampDialogWidth(int preferredWidth, int workAreaWidth)
        {
            int maximum = GetMaximumDialogWidth(workAreaWidth);
            int minimum = Math.Min(MinimumDialogWidth, maximum);
            return Math.Min(maximum, Math.Max(minimum, preferredWidth));
        }

        public static int GetMaximumDialogHeight(int workAreaHeight)
        {
            return Math.Max(1, workAreaHeight - ScreenMargin);
        }

        public static Rectangle GetWorkingArea(IWin32Window owner)
        {
            Control control = owner as Control;
            if (control != null && !control.IsDisposed)
            {
                return Screen.FromControl(control).WorkingArea;
            }

            Screen screen = Screen.PrimaryScreen;
            return screen == null ? new Rectangle(0, 0, 1280, 720) : screen.WorkingArea;
        }

        public static int MeasureTextWidth(string text, int minimum, int maximum)
        {
            int upperBound = Math.Max(minimum, maximum);
            using (Font font = new Font("Microsoft YaHei UI", 10.0f))
            {
                string content = String.IsNullOrEmpty(text) ? " " : text;
                int width = TextRenderer.MeasureText(content, font,
                    new Size(32767, 100),
                    TextFormatFlags.NoPadding | TextFormatFlags.SingleLine).Width + 24;
                return Math.Min(upperBound, Math.Max(minimum, width));
            }
        }

        public static int MeasureTextHeight(string text, int width, int minimum, int maximum)
        {
            int upperBound = Math.Max(minimum, maximum);
            using (Font font = new Font("Microsoft YaHei UI", 10.0f))
            {
                string content = String.IsNullOrEmpty(text) ? " " : text;
                Size measured = TextRenderer.MeasureText(content, font,
                    new Size(Math.Max(1, width - 8), 100000),
                    TextFormatFlags.WordBreak | TextFormatFlags.NoPadding);
                return Math.Min(upperBound, Math.Max(minimum, measured.Height + 12));
            }
        }

        public static DialogResult ShowMessage(IWin32Window owner, string title, string message, string severity, string buttons)
        {
            DialogResult result = DialogResult.Cancel;
            using (AntiDefenderMaterialForm form = new AntiDefenderMaterialForm())
            {
                form.Text = title ?? String.Empty;
                form.StartPosition = owner == null ? FormStartPosition.CenterScreen : FormStartPosition.CenterParent;
                form.MaximizeBox = false;
                form.MinimizeBox = false;
                form.ShowInTaskbar = false;
                string bodyText = message ?? String.Empty;
                Rectangle workingArea = GetWorkingArea(owner);
                int maximumWidth = GetMaximumDialogWidth(workingArea.Width);
                string[] lines = bodyText.Split('\n');
                int longestLineWidth = 0;
                using (Font font = new Font("Microsoft YaHei UI", 10.0f))
                {
                    foreach (string line in lines)
                    {
                        int measuredWidth = TextRenderer.MeasureText(String.IsNullOrEmpty(line) ? " " : line, font,
                            new Size(32767, 100), TextFormatFlags.NoPadding | TextFormatFlags.SingleLine).Width;
                        longestLineWidth = Math.Max(longestLineWidth, measuredWidth);
                    }
                }
                int minimumWidth = Math.Min(MinimumDialogWidth, maximumWidth);
                int dialogWidth = MeasureTextWidth(bodyText, minimumWidth, maximumWidth);
                dialogWidth = Math.Max(dialogWidth, Math.Min(MeasureTextWidth(title, minimumWidth, maximumWidth) + 58, maximumWidth));
                dialogWidth = Math.Max(dialogWidth, Math.Min(longestLineWidth + 108, maximumWidth));
                dialogWidth = Math.Max(dialogWidth, Math.Min(470, maximumWidth));
                dialogWidth = ClampDialogWidth(dialogWidth, workingArea.Width);
                int maximumHeight = Math.Min(720, GetMaximumDialogHeight(workingArea.Height));
                int maximumBodyHeight = Math.Max(1, maximumHeight - 148);
                int bodyHeight = MeasureTextHeight(bodyText, dialogWidth - 102, Math.Min(48, maximumBodyHeight), maximumBodyHeight);
                int dialogHeight = Math.Min(maximumHeight, bodyHeight + 148);
                form.ClientSize = new Size(dialogWidth, dialogHeight);

                MaterialCard card = new MaterialCard();
                card.Location = new Point(12, 64);
                card.Size = new Size(form.ClientSize.Width - 24, form.ClientSize.Height - 76);
                card.Margin = Padding.Empty;
                card.Padding = Padding.Empty;
                card.BackColor = AntiDefenderTheme.Surface;
                form.Controls.Add(card);

                string level = (severity ?? String.Empty).Trim();
                MaterialLabel severityBadge = new MaterialLabel();
                severityBadge.Text = String.Equals(level, "Error", StringComparison.OrdinalIgnoreCase) ? "X" :
                    (String.Equals(level, "Warning", StringComparison.OrdinalIgnoreCase) ? "!" : "i");
                severityBadge.Location = new Point(16, 16);
                severityBadge.Size = new Size(34, 42);
                severityBadge.AutoSize = false;
                severityBadge.Font = new Font("Microsoft YaHei UI", 23.0f, FontStyle.Bold);
                severityBadge.TextAlign = ContentAlignment.MiddleCenter;
                severityBadge.BackColor = AntiDefenderTheme.Surface;
                card.Controls.Add(severityBadge);

                RichTextBox body = new RichTextBox();
                body.Text = bodyText;
                body.Location = new Point(62, 16);
                body.Size = new Size(card.Width - 78, card.Height - 72);
                body.Font = new Font("Microsoft YaHei UI", 10.0f);
                body.ReadOnly = true;
                body.TabStop = false;
                body.BorderStyle = BorderStyle.None;
                body.BackColor = AntiDefenderTheme.Surface;
                body.ForeColor = AntiDefenderTheme.Text;
                body.ScrollBars = RichTextBoxScrollBars.Vertical;
                card.Controls.Add(body);

                bool yesNo = String.Equals(buttons, "YesNo", StringComparison.OrdinalIgnoreCase);
                bool yesNoCancel = String.Equals(buttons, "YesNoCancel", StringComparison.OrdinalIgnoreCase);
                int primaryLeft = card.Width - 116;
                int buttonTop = card.Height - 48;
                MaterialButton primary = new MaterialButton();
                primary.Text = yesNo || yesNoCancel ? "是" : "确定";
                primary.Location = new Point(primaryLeft, buttonTop);
                primary.Size = new Size(100, 36);
                primary.Type = MaterialButton.MaterialButtonType.Contained;
                primary.HighEmphasis = true;
                primary.UseAccentColor = true;
                primary.DialogResult = yesNo || yesNoCancel ? DialogResult.Yes : DialogResult.OK;
                card.Controls.Add(primary);
                form.AcceptButton = primary;

                if (yesNo || yesNoCancel)
                {
                    MaterialButton no = new MaterialButton();
                    no.Text = "否";
                    no.Location = new Point(primaryLeft - 108, buttonTop);
                    no.Size = new Size(100, 36);
                    no.Type = MaterialButton.MaterialButtonType.Outlined;
                    no.DialogResult = DialogResult.No;
                    card.Controls.Add(no);
                    if (yesNoCancel) form.AcceptButton = no;
                    else form.CancelButton = no;
                }

                if (yesNoCancel)
                {
                    MaterialButton cancel = new MaterialButton();
                    cancel.Text = "取消";
                    cancel.Location = new Point(primaryLeft - 216, buttonTop);
                    cancel.Size = new Size(100, 36);
                    cancel.Type = MaterialButton.MaterialButtonType.Outlined;
                    cancel.DialogResult = DialogResult.Cancel;
                    card.Controls.Add(cancel);
                    form.CancelButton = cancel;
                }

                if (String.Equals(level, "Error", StringComparison.OrdinalIgnoreCase))
                {
                    severityBadge.ForeColor = AntiDefenderTheme.Danger;
                    body.ForeColor = AntiDefenderTheme.Danger;
                }
                else if (String.Equals(level, "Warning", StringComparison.OrdinalIgnoreCase))
                {
                    severityBadge.ForeColor = Color.DarkGoldenrod;
                    body.ForeColor = Color.DarkGoldenrod;
                }
                else severityBadge.ForeColor = AntiDefenderTheme.Primary;

                result = owner == null ? form.ShowDialog() : form.ShowDialog(owner);
            }
            return result;
        }
    }
}

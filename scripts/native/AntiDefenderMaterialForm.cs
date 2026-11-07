using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using MaterialSkin;
using MaterialSkin.Controls;

namespace AntiDefender.UI
{
    public sealed class AntiDefenderMaterialForm : MaterialForm
    {
        private const int HeaderHeight = 56;
        private const int HeaderButtonWidth = 46;
        private const int WmNcLButtonDown = 0x00A1;
        private const int HtCaption = 2;
        private const int DwmwaWindowCornerPreference = 33;
        private const int DwmwcpDoNotRound = 1;
        private const int DwmwcpRound = 2;

        private readonly Font _titleFont = new Font("Microsoft YaHei UI", 11.0f, FontStyle.Bold);
        private readonly Icon _brandIcon;
        private readonly Bitmap _brandIconBitmap;
        private HeaderButton _hoveredButton;
        private HeaderButton _pressedButton;
        private static string _brandIconPath = String.Empty;

        private enum HeaderButton { None, Minimize, Maximize, Close }

        public static string BrandIconPath
        {
            get { return _brandIconPath; }
            set { _brandIconPath = value ?? String.Empty; }
        }

        [DllImport("user32.dll")]
        private static extern bool ReleaseCapture();

        [DllImport("user32.dll")]
        private static extern IntPtr SendMessage(IntPtr window, int message, int wParam, int lParam);

        [DllImport("dwmapi.dll", PreserveSig = true)]
        private static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int valueSize);

        public AntiDefenderMaterialForm()
        {
            if (!String.IsNullOrWhiteSpace(_brandIconPath) && System.IO.File.Exists(_brandIconPath))
            {
                try
                {
                    using (Icon sourceIcon = new Icon(_brandIconPath))
                    {
                        _brandIcon = (Icon)sourceIcon.Clone();
                        _brandIconBitmap = _brandIcon.ToBitmap();
                        Icon = _brandIcon;
                    }
                }
                catch
                {
                    if (_brandIcon != null) _brandIcon.Dispose();
                    _brandIcon = null;
                    _brandIconBitmap = null;
                }
            }

            MaterialSkinManager manager = MaterialSkinManager.Instance;
            manager.AddFormToManage(this);
            AntiDefenderTheme.Apply(manager);
            FormStyle = FormStyles.StatusAndActionBar_None;
            FormBorderStyle = FormBorderStyle.None;
            Sizable = false;
            Padding = new Padding(3, HeaderHeight, 3, 3);
            BackColor = AntiDefenderTheme.Background;
        }

        private Rectangle GetButtonBounds(HeaderButton button)
        {
            int index = 0;
            if (button == HeaderButton.Close) index = 0;
            else if (button == HeaderButton.Maximize && MaximizeBox) index = 1;
            else if (button == HeaderButton.Minimize && MinimizeBox) index = MaximizeBox ? 2 : 1;
            else return Rectangle.Empty;
            return new Rectangle(ClientSize.Width - (index + 1) * HeaderButtonWidth, 0, HeaderButtonWidth, HeaderHeight);
        }

        private HeaderButton HitTestButton(Point location)
        {
            if (!ControlBox || location.Y < 0 || location.Y >= HeaderHeight) return HeaderButton.None;
            if (GetButtonBounds(HeaderButton.Close).Contains(location)) return HeaderButton.Close;
            if (MaximizeBox && GetButtonBounds(HeaderButton.Maximize).Contains(location)) return HeaderButton.Maximize;
            if (MinimizeBox && GetButtonBounds(HeaderButton.Minimize).Contains(location)) return HeaderButton.Minimize;
            return HeaderButton.None;
        }

        private void DrawHeaderButton(Graphics graphics, HeaderButton button)
        {
            Rectangle bounds = GetButtonBounds(button);
            if (bounds.IsEmpty) return;

            if (_hoveredButton == button || _pressedButton == button)
            {
                Color overlay = button == HeaderButton.Close ? Color.FromArgb(190, 48, 48) : Color.FromArgb(75, 115, 176);
                Rectangle overlayBounds = new Rectangle(bounds.Left + 5, bounds.Top + 12, bounds.Width - 10, bounds.Height - 24);
                using (GraphicsPath path = CreateRoundedRectanglePath(overlayBounds, 8))
                using (SolidBrush brush = new SolidBrush(overlay)) graphics.FillPath(brush, path);
            }

            int centerX = bounds.Left + bounds.Width / 2;
            int centerY = bounds.Top + bounds.Height / 2;
            using (Pen pen = new Pen(Color.White, 1.8f))
            {
                if (button == HeaderButton.Minimize)
                    graphics.DrawLine(pen, centerX - 7, centerY + 5, centerX + 7, centerY + 5);
                else if (button == HeaderButton.Maximize)
                {
                    if (WindowState == FormWindowState.Maximized)
                    {
                        graphics.DrawRectangle(pen, centerX - 5, centerY - 4, 11, 10);
                        graphics.DrawLine(pen, centerX - 7, centerY - 6, centerX + 4, centerY - 6);
                        graphics.DrawLine(pen, centerX - 7, centerY - 6, centerX - 7, centerY + 4);
                    }
                    else graphics.DrawRectangle(pen, centerX - 6, centerY - 5, 12, 10);
                }
                else if (button == HeaderButton.Close)
                {
                    graphics.DrawLine(pen, centerX - 6, centerY - 6, centerX + 6, centerY + 6);
                    graphics.DrawLine(pen, centerX + 6, centerY - 6, centerX - 6, centerY + 6);
                }
            }
        }

        private static GraphicsPath CreateRoundedRectanglePath(Rectangle bounds, int radius)
        {
            int diameter = radius * 2;
            GraphicsPath path = new GraphicsPath();
            path.AddArc(bounds.Left, bounds.Top, diameter, diameter, 180, 90);
            path.AddArc(bounds.Right - diameter, bounds.Top, diameter, diameter, 270, 90);
            path.AddArc(bounds.Right - diameter, bounds.Bottom - diameter, diameter, diameter, 0, 90);
            path.AddArc(bounds.Left, bounds.Bottom - diameter, diameter, diameter, 90, 90);
            path.CloseFigure();
            return path;
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            base.OnPaint(e);
            System.Drawing.Drawing2D.GraphicsState graphicsState = e.Graphics.Save();
            try
            {
                e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
                e.Graphics.PixelOffsetMode = PixelOffsetMode.HighQuality;
                using (SolidBrush brush = new SolidBrush(AntiDefenderTheme.Primary))
                    e.Graphics.FillRectangle(brush, 0, 0, ClientSize.Width, HeaderHeight);

                int buttonCount = ControlBox ? 1 + (MaximizeBox ? 1 : 0) + (MinimizeBox ? 1 : 0) : 0;
                int titleLeft = 20;
                if (_brandIcon != null)
                {
                    Rectangle iconBounds = new Rectangle(12, 20, 16, 16);
                    e.Graphics.InterpolationMode = InterpolationMode.HighQualityBicubic;
                    e.Graphics.DrawImage(_brandIconBitmap, iconBounds);
                    e.Graphics.InterpolationMode = InterpolationMode.Default;
                    titleLeft = 36;
                }
                Rectangle titleBounds = new Rectangle(titleLeft, 0, Math.Max(0, ClientSize.Width - titleLeft - 16 - buttonCount * HeaderButtonWidth), HeaderHeight);
                TextRenderer.DrawText(e.Graphics, Text, _titleFont, titleBounds, Color.White,
                    TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);

                if (ControlBox)
                {
                    if (MinimizeBox) DrawHeaderButton(e.Graphics, HeaderButton.Minimize);
                    if (MaximizeBox) DrawHeaderButton(e.Graphics, HeaderButton.Maximize);
                    DrawHeaderButton(e.Graphics, HeaderButton.Close);
                }
            }
            finally
            {
                e.Graphics.Restore(graphicsState);
            }
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            base.OnMouseMove(e);
            HeaderButton hovered = HitTestButton(e.Location);
            if (_hoveredButton != hovered)
            {
                _hoveredButton = hovered;
                Invalidate(new Rectangle(0, 0, ClientSize.Width, HeaderHeight));
            }
            Cursor = hovered == HeaderButton.None ? Cursors.Default : Cursors.Hand;
        }

        protected override void OnMouseLeave(EventArgs e)
        {
            base.OnMouseLeave(e);
            _hoveredButton = HeaderButton.None;
            Invalidate(new Rectangle(0, 0, ClientSize.Width, HeaderHeight));
        }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            base.OnMouseDown(e);
            if (e.Button != MouseButtons.Left || e.Y < 0 || e.Y >= HeaderHeight) return;

            _pressedButton = HitTestButton(e.Location);
            if (_pressedButton != HeaderButton.None)
            {
                Capture = true;
                Invalidate(new Rectangle(0, 0, ClientSize.Width, HeaderHeight));
                return;
            }

            ReleaseCapture();
            SendMessage(Handle, WmNcLButtonDown, HtCaption, 0);
        }

        protected override void OnMouseUp(MouseEventArgs e)
        {
            HeaderButton pressed = _pressedButton;
            _pressedButton = HeaderButton.None;
            Capture = false;
            base.OnMouseUp(e);
            Invalidate(new Rectangle(0, 0, ClientSize.Width, HeaderHeight));

            if (e.Button != MouseButtons.Left || pressed != HitTestButton(e.Location)) return;
            if (pressed == HeaderButton.Minimize) WindowState = FormWindowState.Minimized;
            else if (pressed == HeaderButton.Maximize) ToggleMaximize();
            else if (pressed == HeaderButton.Close) Close();
        }

        protected override void OnMouseDoubleClick(MouseEventArgs e)
        {
            base.OnMouseDoubleClick(e);
            if (e.Button == MouseButtons.Left && e.Y >= 0 && e.Y < HeaderHeight &&
                HitTestButton(e.Location) == HeaderButton.None) ToggleMaximize();
        }

        private void ToggleMaximize()
        {
            if (MaximizeBox && ControlBox)
            {
                if (WindowState == FormWindowState.Maximized)
                    WindowState = FormWindowState.Normal;
                else
                {
                    MaximizedBounds = Screen.FromControl(this).WorkingArea;
                    WindowState = FormWindowState.Maximized;
                }
            }
        }

        protected override void OnTextChanged(EventArgs e)
        {
            base.OnTextChanged(e);
            Invalidate(new Rectangle(0, 0, ClientSize.Width, HeaderHeight));
        }

        protected override void OnResize(EventArgs e)
        {
            base.OnResize(e);
            ApplyWindowCornerPreference();
            Invalidate(new Rectangle(0, 0, ClientSize.Width, HeaderHeight));
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            ApplyWindowCornerPreference();
        }

        private void ApplyWindowCornerPreference()
        {
            if (!IsHandleCreated) return;

            int preference = WindowState == FormWindowState.Maximized
                ? DwmwcpDoNotRound
                : DwmwcpRound;
            try
            {
                DwmSetWindowAttribute(Handle, DwmwaWindowCornerPreference, ref preference, sizeof(int));
            }
            catch (DllNotFoundException) { }
            catch (EntryPointNotFoundException) { }
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing)
            {
                _titleFont.Dispose();
                if (_brandIcon != null) _brandIcon.Dispose();
                if (_brandIconBitmap != null) _brandIconBitmap.Dispose();
            }
            base.Dispose(disposing);
        }
    }
}

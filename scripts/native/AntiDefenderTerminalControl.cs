using System;
using System.Collections.Generic;
using System.Drawing;
using System.Text;
using System.Windows.Forms;

namespace AntiDefender.UI
{
    public sealed class AntiDefenderTerminalControl : UserControl
    {
        private sealed class Cell
        {
            public char Character;
            public int Foreground;
            public int Background;
        }

        private readonly List<Cell[]> _rows = new List<Cell[]>();
        private readonly Font _terminalFont = new Font("Consolas", 9.0f, FontStyle.Regular, GraphicsUnit.Point);
        private readonly StringBuilder _escape = new StringBuilder();
        private int _columns = 100;
        private int _visibleRows = 18;
        private int _cursorX;
        private int _cursorY;
        private int _foreground = 7;
        private int _background = 0;
        private int _escapeState;

        public event Action<string> InputAvailable;
        public short Columns { get { return unchecked((short)_columns); } }
        public short Rows { get { return unchecked((short)_visibleRows); } }

        public AntiDefenderTerminalControl()
        {
            BackColor = Color.FromArgb(18, 22, 28);
            ForeColor = Color.Gainsboro;
            TabStop = true;
            DoubleBuffered = true;
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer, true);
            Reset();
        }

        public void Reset()
        {
            UpdateDimensions();
            _rows.Clear();
            _rows.Add(CreateRow());
            _cursorX = 0;
            _cursorY = 0;
            _foreground = 7;
            _background = 0;
            _escapeState = 0;
            _escape.Length = 0;
            Invalidate();
        }

        public void AppendOutput(string text)
        {
            if (String.IsNullOrEmpty(text)) return;
            for (int i = 0; i < text.Length; i++)
            {
                char ch = text[i];
                if (_escapeState == 1)
                {
                    if (ch == '[') { _escapeState = 2; _escape.Length = 0; }
                    else if (ch == ']') _escapeState = 3;
                    else _escapeState = 0;
                    continue;
                }
                if (_escapeState == 3)
                {
                    if (ch == '\u0007') _escapeState = 0;
                    else if (ch == '\u001b') _escapeState = 4;
                    continue;
                }
                if (_escapeState == 4)
                {
                    _escapeState = ch == '\\' ? 0 : 3;
                    continue;
                }
                if (_escapeState == 2)
                {
                    if (ch >= '@' && ch <= '~')
                    {
                        ApplyCsi(_escape.ToString(), ch);
                        _escapeState = 0;
                        _escape.Length = 0;
                    }
                    else if (_escape.Length < 128) _escape.Append(ch);
                    else { _escapeState = 0; _escape.Length = 0; }
                    continue;
                }
                if (ch == '\u001b') { _escapeState = 1; continue; }
                if (ch == '\r') { _cursorX = 0; continue; }
                if (ch == '\n') { NewLine(); continue; }
                if (ch == '\b') { if (_cursorX > 0) _cursorX--; continue; }
                if (ch == '\t') { _cursorX = Math.Min(_columns - 1, ((_cursorX / 8) + 1) * 8); continue; }
                if (Char.IsControl(ch)) continue;
                EnsureCursor();
                Cell cell = _rows[_cursorY][_cursorX];
                cell.Character = ch;
                cell.Foreground = _foreground;
                cell.Background = _background;
                _cursorX++;
                if (_cursorX >= _columns) NewLine();
            }
            Invalidate();
        }

        protected override void OnResize(EventArgs e)
        {
            base.OnResize(e);
            if (_rows.Count > 0)
            {
                UpdateDimensions();
                Invalidate();
            }
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            base.OnPaint(e);
            e.Graphics.Clear(BackColor);
            float cellWidth = e.Graphics.MeasureString("W", _terminalFont).Width;
            float cellHeight = _terminalFont.GetHeight(e.Graphics);
            int firstRow = Math.Max(0, _rows.Count - _visibleRows);
            int lastRow = Math.Min(_rows.Count, firstRow + _visibleRows);
            for (int y = firstRow; y < lastRow; y++)
            {
                Cell[] row = _rows[y];
                int rowY = y - firstRow;
                for (int x = 0; x < _columns; x++)
                {
                    Cell cell = row[x];
                    if (cell.Character == ' ' && cell.Background == 0) continue;
                    RectangleF rect = new RectangleF(x * cellWidth, rowY * cellHeight, cellWidth + 1, cellHeight + 1);
                    if (cell.Background != 0) using (SolidBrush bg = new SolidBrush(GetColor(cell.Background))) e.Graphics.FillRectangle(bg, rect);
                    if (cell.Character != ' ') using (SolidBrush fg = new SolidBrush(GetColor(cell.Foreground))) e.Graphics.DrawString(cell.Character.ToString(), _terminalFont, fg, rect.Location);
                }
            }
            if (Focused)
            {
                int yCursor = _cursorY - firstRow;
                if (yCursor >= 0 && yCursor < _visibleRows)
                    e.Graphics.FillRectangle(Brushes.Gainsboro, _cursorX * cellWidth, yCursor * cellHeight + cellHeight - 2, cellWidth, 2);
            }
        }

        protected override void OnKeyPress(KeyPressEventArgs e)
        {
            base.OnKeyPress(e);
            if (!Char.IsControl(e.KeyChar) || e.KeyChar == '\r' || e.KeyChar == '\n') RaiseInput(e.KeyChar == '\r' || e.KeyChar == '\n' ? "\r" : e.KeyChar.ToString());
            e.Handled = true;
        }

        protected override void OnKeyDown(KeyEventArgs e)
        {
            string value = null;
            if (e.Control && e.KeyCode == Keys.C) value = "\u0003";
            else if (e.KeyCode == Keys.Enter) value = "\r";
            else if (e.KeyCode == Keys.Back) value = "\u007f";
            else if (e.KeyCode == Keys.Escape) value = "\u001b";
            else if (e.KeyCode == Keys.Up) value = "\u001b[A";
            else if (e.KeyCode == Keys.Down) value = "\u001b[B";
            else if (e.KeyCode == Keys.Right) value = "\u001b[C";
            else if (e.KeyCode == Keys.Left) value = "\u001b[D";
            if (value != null) { RaiseInput(value); e.Handled = true; e.SuppressKeyPress = true; }
            base.OnKeyDown(e);
        }

        private void RaiseInput(string value)
        {
            Action<string> handler = InputAvailable;
            if (handler != null) handler(value);
        }

        private Cell[] CreateRow()
        {
            Cell[] row = new Cell[_columns];
            for (int i = 0; i < row.Length; i++) row[i] = new Cell { Character = ' ', Foreground = 7, Background = 0 };
            return row;
        }

        private void EnsureCursor()
        {
            while (_rows.Count <= _cursorY) _rows.Add(CreateRow());
        }

        private void NewLine()
        {
            _cursorX = 0;
            _cursorY++;
            EnsureCursor();
            if (_rows.Count > 2000)
            {
                _rows.RemoveAt(0);
                _cursorY = Math.Max(0, _cursorY - 1);
            }
        }

        private void UpdateDimensions()
        {
            int newColumns;
            int newRows;
            using (Graphics graphics = CreateGraphics())
            {
                float cellWidth = Math.Max(1.0f, graphics.MeasureString("W", _terminalFont).Width);
                float cellHeight = Math.Max(1.0f, _terminalFont.GetHeight(graphics));
                newColumns = Math.Max(40, (int)(Width / cellWidth));
                newRows = Math.Max(8, (int)(Height / cellHeight));
            }
            _visibleRows = newRows;
            if (newColumns != _columns)
            {
                for (int rowIndex = 0; rowIndex < _rows.Count; rowIndex++)
                {
                    Cell[] oldRow = _rows[rowIndex];
                    Cell[] newRow = new Cell[newColumns];
                    int copyLength = Math.Min(oldRow.Length, newColumns);
                    Array.Copy(oldRow, newRow, copyLength);
                    for (int x = copyLength; x < newColumns; x++) newRow[x] = new Cell { Character = ' ', Foreground = 7, Background = 0 };
                    _rows[rowIndex] = newRow;
                }
                _columns = newColumns;
                _cursorX = Math.Min(_cursorX, _columns - 1);
            }
        }

        private void ApplyCsi(string parameters, char command)
        {
            string[] values = parameters.Split(';');
            int defaultValue = command == 'K' || command == 'J' ? 0 : 1;
            int first = ParseParameter(values, 0, defaultValue);
            if (command == 'm')
            {
                for (int i = 0; i < values.Length; i++)
                {
                    int code = ParseParameter(values, i, 0);
                    if (code == 0) { _foreground = 7; _background = 0; }
                    else if (code >= 30 && code <= 37) _foreground = code - 30;
                    else if (code >= 90 && code <= 97) _foreground = code - 90 + 8;
                    else if (code >= 40 && code <= 47) _background = code - 40;
                    else if (code >= 100 && code <= 107) _background = code - 100 + 8;
                    else if (code == 39) _foreground = 7;
                    else if (code == 49) _background = 0;
                }
            }
            else if (command == 'H' || command == 'f')
            {
                _cursorY = Math.Max(0, ParseParameter(values, 0, 1) - 1);
                _cursorX = Math.Max(0, ParseParameter(values, 1, 1) - 1);
                EnsureCursor();
            }
            else if (command == 'A') _cursorY = Math.Max(0, _cursorY - first);
            else if (command == 'B') { _cursorY += first; EnsureCursor(); }
            else if (command == 'C') _cursorX = Math.Min(_columns - 1, _cursorX + first);
            else if (command == 'D') _cursorX = Math.Max(0, _cursorX - first);
            else if (command == 'J' && (first == 2 || first == 3))
            {
                _rows.Clear(); _rows.Add(CreateRow()); _cursorX = 0; _cursorY = 0;
            }
            else if (command == 'K')
            {
                EnsureCursor();
                int start = first == 1 ? 0 : _cursorX;
                int end = first == 1 ? _cursorX : _columns - 1;
                if (first == 2) { start = 0; end = _columns - 1; }
                for (int x = start; x <= end; x++) _rows[_cursorY][x] = new Cell { Character = ' ', Foreground = 7, Background = 0 };
            }
        }

        private static int ParseParameter(string[] values, int index, int fallback)
        {
            int value;
            return index < values.Length && Int32.TryParse(values[index], out value) ? value : fallback;
        }

        private static Color GetColor(int index)
        {
            Color[] colors = new Color[] { Color.Black, Color.FromArgb(205, 49, 49), Color.FromArgb(13, 188, 121), Color.FromArgb(229, 229, 16), Color.FromArgb(36, 114, 200), Color.FromArgb(188, 63, 188), Color.FromArgb(17, 168, 205), Color.Gainsboro, Color.Gray, Color.Salmon, Color.LightGreen, Color.LightYellow, Color.LightSkyBlue, Color.Plum, Color.LightCyan, Color.White };
            return colors[Math.Max(0, Math.Min(colors.Length - 1, index))];
        }
    }
}

using System.Drawing;
using MaterialSkin;

namespace AntiDefender.UI
{
    public static class AntiDefenderTheme
    {
        public static readonly Color Primary = Color.FromArgb(63, 81, 181);
        public static readonly Color PrimaryDark = Color.FromArgb(48, 63, 159);
        public static readonly Color PrimaryLight = Color.FromArgb(197, 202, 233);
        public static readonly Color Accent = Color.FromArgb(255, 64, 129);
        public static readonly Color Background = Color.FromArgb(250, 250, 250);
        public static readonly Color Surface = Color.White;
        public static readonly Color Text = Color.FromArgb(33, 33, 33);
        public static readonly Color MutedText = Color.FromArgb(117, 117, 117);
        public static readonly Color Danger = Color.FromArgb(174, 48, 48);
        public static readonly Color ReadyBackground = Color.FromArgb(232, 247, 238);
        public static readonly Color ReadyText = Color.FromArgb(39, 112, 73);
        public static readonly Color RunningBackground = Color.FromArgb(232, 242, 255);
        public static readonly Color RunningText = Color.FromArgb(37, 86, 148);
        public static readonly Color StoppingBackground = Color.FromArgb(255, 244, 220);
        public static readonly Color StoppingText = Color.FromArgb(151, 95, 24);

        public static void Apply(MaterialSkinManager manager)
        {
            manager.Theme = MaterialSkinManager.Themes.LIGHT;
            manager.ColorScheme = new ColorScheme(
                Primary, PrimaryDark, PrimaryLight, Accent, TextShade.WHITE);
        }
    }
}

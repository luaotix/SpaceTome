// Optional historical comparison only. The ordinary Rust build never loads this assembly.
using System;
using System.IO;
using System.Drawing;
using System.Drawing.Imaging;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Windows.Forms;
// The harness prepends the verified reference assembly namespace.

static class Reference {
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] static extern int GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr window, int message, IntPtr w, IntPtr l);
    static NotesWindow window;
    static int Px(int units) { return units * GetDpiForWindow(window.Handle) / 96; }
    static object Call(string method, params object[] args) {
        return typeof(NotesWindow).GetMethod(method, BindingFlags.NonPublic | BindingFlags.Instance).Invoke(window, args);
    }
    static System.Collections.Generic.IEnumerable<Control> Children(Control root) {
        foreach (Control c in root.Controls) {
            if (!c.Visible) continue;
            yield return c;
            foreach(Control item in Children(c)) yield return item;
        }
    }
    static void Resize(int w, int h) {
        window.Bounds = new Rectangle(10, 10, Px(w), Px(h));
        Application.DoEvents();
        Call("ApplyToolbarVisibility", true);
        Call("LayoutBar");
        Application.DoEvents();
    }
    static void Snap(string name) {
        Application.DoEvents();
        window.Refresh();
        using (var bitmap = new Bitmap(window.Width, window.Height)) {
            bitmap.SetResolution(GetDpiForWindow(window.Handle), GetDpiForWindow(window.Handle));
            window.DrawToBitmap(bitmap, window.ClientRectangle);
            using (var g = Graphics.FromImage(bitmap)) {
                foreach (Control editor in window.Controls.Find("NoteEditor", true)) {
                    if (!editor.Visible) continue;
                    var origin = window.PointToClient(editor.PointToScreen(Point.Empty));
                    var target = new Rectangle(origin, editor.Parent.ClientSize);
                    using (var page = new Bitmap(editor.Width, editor.Height))
                    using (var graphics = Graphics.FromImage(page)) {
                        var dc = graphics.GetHdc();
                        try { SendMessage(editor.Handle, 0x318, dc, new IntPtr(4)); }
                        finally { graphics.ReleaseHdc(dc); }
                        g.DrawImage(page, target, new Rectangle(Point.Empty, target.Size), GraphicsUnit.Pixel);
                    }
                }
            }
            bitmap.Save(name + ".png", ImageFormat.Png);
        }
    }
    static byte[] Pixels(Bitmap image) {
        var area = new Rectangle(0, 0, image.Width, image.Height);
        var info = image.LockBits(area, ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
        try {
            byte[] pixels = new byte[image.Width * image.Height * 4];
            for (int y = 0; y < image.Height; ++y) {
                Marshal.Copy(IntPtr.Add(info.Scan0, y * info.Stride), pixels, y * image.Width * 4, image.Width * 4);
            }
            return pixels;
        } finally {
            image.UnlockBits(info);
        }
    }
    static void Compare(string other) {
        int count = 0, identical = 0;
        using (var csv = new StreamWriter("../comparison.csv")) {
            csv.WriteLine("scene,width,height,toolbar_rows,toolbar_pixels_changed,other_pixels_changed,changed_over_5");
            foreach (var path in Directory.GetFiles(".", "*.png").OrderBy(n => n)) {
                var name = Path.GetFileNameWithoutExtension(path);
                using (var a = new Bitmap(path))
                using (var b = new Bitmap(Path.Combine(other, name + ".png"))) {
                    if (a.Size != b.Size) throw new InvalidDataException("Window size differs in " + name);
                    byte[] p = Pixels(a), q = Pixels(b);
                    int rows = name == "hidden" ? 0 : (int)Math.Round(a.VerticalResolution) * 36 / 96;
                    int toolbar = 0, body = 0, over5 = 0;
                    for (int i = 0; i < p.Length; i += 4) {
                        int delta = Math.Max(Math.Abs(p[i] - q[i]),
                            Math.Max(Math.Abs(p[i+1] - q[i+1]), Math.Abs(p[i+2] - q[i+2])));
                        if (delta == 0) continue;
                        if (i < rows * a.Width * 4) ++toolbar;
                        else ++body;
                        if (delta > 5) ++over5;
                    }
                    ++count;
                    if (toolbar + body == 0) ++identical;
                    else Console.WriteLine("{0} changed pixels, toolbar {1}, other {2}", name, toolbar, body);
                    csv.WriteLine("{0},{1},{2},{3},{4},{5},{6}", name, a.Width, a.Height, rows, toolbar, body, over5);
                }
            }
        }
        if (count == 0) throw new InvalidDataException("Reference captures missing");
        Console.WriteLine("{0}/{1} exact RGB matches", identical, count);
    }
    [STAThread] static void Main(string[] args) {
        bool logical = Environment.GetEnvironmentVariable("SPACE_PAPER_TEST_DPI") == "96";
        SetProcessDpiAwarenessContext(new IntPtr(logical ? -1 : -4));
        if (args[0] == "--compare") { Compare(args[1]); return; }
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        using (window = new NotesWindow(args[0], args[1])) {
            window.Show();
            Application.DoEvents();
            Console.WriteLine("Reference DPI {0}", GetDpiForWindow(window.Handle));
            if (logical && GetDpiForWindow(window.Handle)!=96) throw new InvalidOperationException("Expected 96 DPI");
            Resize(800,540);
            Snap("main");
            var scroll = Children(window).OfType<NoteScroll>().Single();
            scroll.Pulse();
            Snap("pulse");
            var setHover = typeof(NoteScroll).GetMethod("SetHover", BindingFlags.NonPublic | BindingFlags.Instance);
            setHover.Invoke(scroll, new object[]{true});
            Snap("hover");
            scroll.ScrollToFraction(.5);
            Snap("middle");
            scroll.ScrollToFraction(0);
            setHover.Invoke(scroll,new object[]{false});
            var page = Children(window).OfType<NotePage>().Single();
            foreach (var paper in new string[]{"snow","frost","blue","paper","sage"}) {
                page.SetPaper(paper);
                scroll.Pulse();
                Snap(paper);
            }
            var main=Children(window).OfType<MarkdownEditor>().Single();
            main.ScrollByPageOverlap(1);
            scroll.Pulse();
            Snap("page-down");
            main.ScrollByPageOverlap(-1);
            scroll.Pulse();
            Snap("page-up");
            scroll.ScrollToFraction(0);
            typeof(NoteScroll).GetField("displayed",BindingFlags.NonPublic | BindingFlags.Instance).SetValue(scroll,false);
            Resize(480,300);
            Snap("small");
            Resize(1100,640);
            Snap("large");
            Call("OpenFixedDual");
            Resize(800,540);
            Snap("dual");
            Call("CycleOrSwapPanes");
            Snap("dual-swapped");
            Call("CycleOrSwapPanes");
            Call("ToggleShortcutsView");
            Resize(800,540);
            Snap("help");
            var guide = Children(window).OfType<NoteShortcutsView>().Single();
            guide.ScrollByPage(1);
            Snap("help-page");
            typeof(NoteShortcutsView).GetMethod("SetScroll", BindingFlags.NonPublic | BindingFlags.Instance)
                .Invoke(guide, new object[]{Int32.MaxValue});
            Snap("help-end");
            guide.ResetScroll();
            Resize(1220,700);
            Snap("help-wide");
            Resize(800,540);
            Call("ToggleShortcutsView");
            for (int i = 2; i <= 5; i++) {
                Call("CycleTab",1);
                Resize(800,540);
                Snap(new string[]{"code","table","triple","last"}[i-2]);
                if (i == 2 || i == 3) {
                    var entry = Children(window).OfType<MarkdownEditor>().Single();
                    int offset = entry.Text.IndexOf(i == 2 ? "Lake" : "下午", StringComparison.Ordinal);
                    entry.RevealFindMatch(offset, 2);
                    Snap(i == 2 ? "code-source" : "table-source");

                    if (i == 2) {
                        entry.RevealFindMatch(entry.Text.IndexOf("地图", StringComparison.Ordinal), 2);
                        Snap("list-source");

                        foreach(var entryName in new[]{"inline","heading","list-first"}) {
                            string needle = entryName == "inline" ? "Metro" : entryName == "heading" ? "城市" : "车票";
                            entry.RevealFindMatch(entry.Text.IndexOf(needle, StringComparison.Ordinal), 2);
                            Snap(entryName);
                        }
                    }
                }
            }
            Call("SelectFixedSingle");
            Resize(800,540);
            var editor = Children(window).OfType<MarkdownEditor>().Single();
            editor.ToggleParagraphMark(2);
            Snap("mark");
            editor.ToggleParagraphMark(2);
            Call("ToggleFind");
            editor.Focus();
            Snap("find-empty");
            window.Controls.Find("FindText",true)[0].Text="车站";
            editor.Focus();
            Snap("find");
            Call("ToggleFind");
            editor.Select(0,0);
            Call("ToggleParagraphNumbers");
            Snap("plain");
            Call("ApplyToolbarVisibility",false);
            Snap("hidden");
            Call("ApplyToolbarVisibility",true);
            Call("ToggleParagraphNumbers");
            var current = typeof(NotesWindow).GetField("currentDoc", BindingFlags.NonPublic | BindingFlags.Instance).GetValue(window);
            foreach (int pt in new[]{12,24,30,16}) {
                Call("SetFontSize",current,pt);
                if (pt != 16) Snap("font-" + pt);
            }
            foreach (double gap in new[]{0.0,20.0,12.5}) {
                Call("SetParagraphSpacing",current,gap);
                if (gap != 12.5) Snap("gap-" + (int)gap);
            }
            Call("AdjustOpacity",-600);
            Call("ToggleTopMost");
            Snap("unpinned");
            Call("ToggleTopMost");
            Call("AdjustOpacity",600);
            var button = window.Controls.Find("MoreMenuButton",true)[0];
            var methods = BindingFlags.NonPublic | BindingFlags.Instance;
            typeof(NoteToolButton).GetMethod("OnMouseEnter",methods).Invoke(button,new object[]{EventArgs.Empty});
            Snap("tool-hover");
            typeof(NoteToolButton).GetMethod("OnMouseLeave",methods).Invoke(button,new object[]{EventArgs.Empty});
            window.Close();
        }
    }
}

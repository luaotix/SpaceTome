// Two synthetic foreground targets, only on the test's private desktop.
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Forms;

internal static class FixtureWindow {
    [DllImport("user32.dll")] static extern IntPtr GetProcessWindowStation();
    [DllImport("user32.dll")] static extern bool GetUserObjectInformationW(
        IntPtr h, int idx, [Out] int[] flags, int size, out int needed);

    [STAThread]
    public static int Main() {
        var flags = new int[3];
        int needed;
        var root = new DirectoryInfo(AppDomain.CurrentDomain.BaseDirectory);
        if (!GetUserObjectInformationW(GetProcessWindowStation(),1,flags,12,out needed)
            || (flags[2]&1)!=0 || !root.Name.StartsWith("pairs-input-")
            || root.Parent.Name!=".artifacts") return 81;
        using (var form=new Form())
        using (var stop=new Timer { Interval = 30000 }) {
            form.Shown += (s,e) => {
                Console.WriteLine(form.Handle.ToInt64());
                Console.Out.Flush();
            };
            stop.Tick += (s,e) => form.Close();
            stop.Start();
            Application.Run(form);
        }
        return 0;
    }
}

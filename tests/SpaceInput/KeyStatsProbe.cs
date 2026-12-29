// Test host for the exact KeyStats 1.57 Windows assembly. No normal App
// startup, user profile, UI, telemetry, sync or system input generation.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Serialization;
using KeyStats.Services;
using KeyStats.Models;
using KeyStats.Helpers;

internal static class KeyStatsProbe {
    [DllImport("user32.dll")] static extern IntPtr GetProcessWindowStation();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] static extern bool UnhookWindowsHookEx(IntPtr hook);
    [DllImport("user32.dll")] static extern bool GetUserObjectInformationW(
        IntPtr h, int idx, [Out] int[] flags, int size, out int needed);
    [DllImport("winmm.dll")] static extern uint timeBeginPeriod(uint ms);
    [DllImport("winmm.dll")] static extern uint timeEndPeriod(uint ms);
    [DllImport("kernel32.dll")] static extern void Sleep(uint ms);
    delegate IntPtr Callback(int code, IntPtr message, IntPtr data);
    const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;
    static readonly Type Manager = typeof(StatsManager);
    static readonly object Gate = new object();

    static void Set(StatsManager instance, string name, object value) {
        Manager.GetField(name, Private).SetValue(instance, value);
    }
    static void Call(StatsManager instance, string name) {
        Manager.GetMethod(name, Private).Invoke(instance, null);
    }
    static StatsManager Create(string data) {
        // The vendor constructor unconditionally reads and saves LocalAppData.
        // Reproduce its in-memory defaults and wire up its original methods
        // without calling that constructor. The probe is pinned by SHA-256.
        var s = (StatsManager)FormatterServices.GetUninitializedObject(Manager);
        Set(s, "_lock", Gate);
        Set(s, "_midnightTimerLock", new object());
        Set(s, "_recentKeyTimestamps", new Queue<DateTime>());
        Set(s, "_recentClickTimestamps", new Queue<DateTime>());
        Set(s, "_saveInterval", 2000.0);
        Set(s, "_statsUpdateDebounceInterval", 300.0);
        Set(s, "_mouseMoveIdleUpdateInterval", 350.0);
        Set(s, "_settingsSaveInterval", 500.0);
        Set(s, "_dataFolder", data);
        Set(s, "_statsFilePath", Path.Combine(data, "daily_stats.json"));
        Set(s, "_historyFilePath", Path.Combine(data, "history.json"));
        Set(s, "_settingsFilePath", Path.Combine(data, "settings.json"));
        Set(s, "<History>k__BackingField", new Dictionary<string, DailyStats>());
        Set(s, "<CurrentStats>k__BackingField", new DailyStats());
        Set(s, "<Settings>k__BackingField", new AppSettings {
            NotificationsEnabled = false, AnalyticsEnabled = false
        });
        Manager.GetField("_instance", BindingFlags.Static | BindingFlags.NonPublic).SetValue(null, s);
        Call(s, "UpdateNotificationBaselines");
        Call(s, "SaveStats");
        Call(s, "SetupMidnightReset");
        Call(s, "SetupInputMonitor");
        return s;
    }
    static Callback Bind(InputMonitorService monitor, string method) {
        return (Callback)Delegate.CreateDelegate(typeof(Callback), monitor,
            typeof(InputMonitorService).GetMethod(method, Private));
    }
    // Run once outside all timing samples. Touch only this private process's
    // own hooks. No pointer movement, keyboard emulation or user profile.
    static void LegacyRecovery(InputMonitorService monitor) {
        var type = typeof(InputMonitorService);
        var keyboard = type.GetField("_keyboardHookId",Private);
        var mouse = type.GetField("_mouseHookId",Private);
        var last = type.GetField("_lastHookCallbackTick",Private);
        var position = type.GetField("_lastCursorPos",Private);
        var check = type.GetMethod("WatchdogCallback",Private);
        Action tick = () => {
            var old = Activator.CreateInstance(position.FieldType);
            position.FieldType.GetField("x",Private|BindingFlags.Public).SetValue(old,int.MinValue);
            position.SetValue(monitor,old); // simulate movement at the watchdog boundary
            check.Invoke(monitor,new object[]{null});
        };
        monitor.StartMonitoring();
        try {
            // Drive the original timer callback deterministically in this test.
            ((System.Threading.Timer)type.GetField("_watchdogTimer",Private)
                .GetValue(monitor)).Change(-1,-1);
            var oldKey = (IntPtr)keyboard.GetValue(monitor);
            var oldMouse = (IntPtr)mouse.GetValue(monitor);
            if (!UnhookWindowsHookEx(oldKey)) throw new Exception("Keyboard removal failed");
            last.SetValue(monitor,unchecked(Environment.TickCount-6000));
            var motion = Bind(monitor,"MouseHookCallback");
            var buffer = GCHandle.Alloc(new int[8],GCHandleType.Pinned);
            try { motion(0,(IntPtr)512,buffer.AddrOfPinnedObject()); }
            finally { buffer.Free(); }
            tick();
            if (oldKey != (IntPtr)keyboard.GetValue(monitor) ||
                oldMouse != (IntPtr)mouse.GetValue(monitor))
                throw new Exception("Unexpected repair with active mouse");
            Console.WriteLine("PASS KeyStats 1.57 keyboard remains removed while mouse callbacks continue");
            if (!UnhookWindowsHookEx(oldMouse)) throw new Exception("Mouse removal failed");
            last.SetValue(monitor,unchecked(Environment.TickCount-6000));
            tick();
            var key = (IntPtr)keyboard.GetValue(monitor);
            var pointer = (IntPtr)mouse.GetValue(monitor);
            if (key==oldKey || pointer==oldMouse ||
                !UnhookWindowsHookEx(key) || !UnhookWindowsHookEx(pointer))
                throw new Exception("Original watchdog did not replace both handles");
            Console.WriteLine("PASS KeyStats 1.57 both restored after shared silence with simulated movement");
        } finally { monitor.StopMonitoring(); }
    }
    static void Signal(string s) {
        Console.WriteLine(s);
        Console.Out.Flush();
        if (Console.ReadLine() != "go") throw new IOException("closed test pipe");
    }
    static long Percentile(long[] ticks, int n, int p) {
        return n == 0 ? 0 : (long)(ticks[(n-1)*p/100] * 1e9 / Stopwatch.Frequency);
    }
    static void Drain(StatsManager s, int keys, int clicks) {
        var wait = Stopwatch.StartNew();
        do {
            lock (Gate) {
                if (s.CurrentStats.KeyPresses >= keys && s.CurrentStats.TotalClicks >= clicks) return;
            }
            Sleep(1);
        } while (wait.ElapsedMilliseconds < 3000);
        // Preserve unexpected counts for the independent comparison.
    }
    static void Replay(StatsManager s, InputMonitorService monitor, string root, int keys, int clicks) {
        int initial = 200;
        if (File.Exists(Path.Combine(root,"populated"))) {
            var preload = (Action<string,string,string>)Delegate.CreateDelegate(
                typeof(Action<string,string,string>),s,Manager.GetMethod("OnKeyPressed",Private));
            for (int i=0; i<100; ++i) {
                string app = "fixture"+i.ToString("000");
                for (char k='A';k<='Z';++k) preload(k.ToString(),app,app);
            }
            initial += 2600;
        }
        var keyboard = Bind(monitor, "KeyboardHookCallback");
        var mouse = Bind(monitor, "MouseHookCallback");
        var bytes = File.ReadAllBytes(Path.Combine(root, "fixture.bin"));
        var ticks = new long[bytes.Length/24];
        var buffer = new int[8];
        var pin = GCHandle.Alloc(buffer, GCHandleType.Pinned);
        var ptr = pin.AddrOfPinnedObject();
        try {
            buffer[0] = 90; buffer[1] = 44;
            for (int j = 0; j < 200; ++j) {
                buffer[2]=0; keyboard(0,(IntPtr)256,ptr);
                buffer[2]=128; keyboard(0,(IntPtr)257,ptr);
            }
            Drain(s,initial,0);
            if (timeBeginPeriod(1) != 0) throw new Exception("timeBeginPeriod");
            Signal("READY");
            int n = 0;
            var panel = IntPtr.Zero;
            var elapsed = Stopwatch.StartNew();
            for (int i=0;i<bytes.Length;i+=24) {
                int ms=BitConverter.ToInt32(bytes,i), msg=BitConverter.ToInt32(bytes,i+4);
                if (ms>0) {
                    long left;
                    while ((left=ms-elapsed.ElapsedMilliseconds)>0) Sleep((uint)left);
                }
                if (msg==0) continue;
                if (msg==0x10000) {
                    monitor.HandleSystemResume();
                    s.HandleSystemResume();
                    continue;
                }
                if (msg==0x10001) {
                    // Match the Rust fixture's explicit test window. Keep the
                    // original key callback, worker pool, resolver and recorder.
                    Drain(s,initial+n/2,0);
                    if (panel==IntPtr.Zero) {
                        var record = (Action<string,string,string>)Delegate.CreateDelegate(
                            typeof(Action<string,string,string>),s,Manager.GetMethod("OnKeyPressed",Private));
                        monitor.KeyPressed -= record;
                        monitor.KeyPressed += (keyName,unused,label) => {
                            uint pid;
                            GetWindowThreadProcessId(panel,out pid);
                            var app = ActiveWindowManager.ResolveAppInfo(panel,pid);
                            record(keyName,app.AppName,app.DisplayName);
                        };
                    }
                    var targets=File.ReadAllLines(Path.Combine(root,"panels.txt"));
                    panel=new IntPtr(long.Parse(targets[BitConverter.ToInt32(bytes,i+8)]));
                    continue;
                }
                bool key=msg<512;
                buffer[0]=BitConverter.ToInt32(bytes,i+8);
                buffer[1]=BitConverter.ToInt32(bytes,i+12);
                int flags=BitConverter.ToInt32(bytes,i+20);
                buffer[2]=key ? flags : BitConverter.ToInt32(bytes,i+16);
                buffer[3]=key ? 0 : flags;
                var callback=key ? keyboard : mouse;
                long t=Stopwatch.GetTimestamp();
                callback(0,(IntPtr)msg,ptr);
                ticks[n++]=Stopwatch.GetTimestamp()-t;
            }
            Drain(s,initial+keys,clicks);
            long us=(long)(elapsed.ElapsedTicks*1e6/Stopwatch.Frequency);
            Signal("DONE");
            timeEndPeriod(1);
            Array.Sort(ticks,0,n);
            Console.WriteLine("TIMING {0} {1} {2} {3} {4}",us,n,Percentile(ticks,n,50),
                              Percentile(ticks,n,95),Percentile(ticks,n,99));
            Sleep(100); // allow the last asynchronous scroll/distance update to finish
        } finally { pin.Free(); }
    }
    public static int Main(string[] args) {
        var flags = new int[3];
        int needed;
        var root = new DirectoryInfo(AppDomain.CurrentDomain.BaseDirectory);
        if (!GetUserObjectInformationW(GetProcessWindowStation(),1,flags,12,out needed)
            || (flags[2]&1)!=0 || !root.Name.StartsWith("pairs-input-")
            || root.Parent.Name!=".artifacts") return 81;
        if (args.Length==1 && args[0]=="--faults") {
            using (var monitor=InputMonitorService.Instance) LegacyRecovery(monitor);
            return 0;
        }
        if (args.Length!=2) return 81;
        var data = Path.Combine(root.FullName,"LegacyData");
        if (Directory.Exists(data)) return 82;
        Directory.CreateDirectory(data);
        using (var monitor=InputMonitorService.Instance)
        using (var s=Create(data)) {
            monitor.StartMonitoring();
            try { Replay(s,monitor,root.FullName,int.Parse(args[0]),int.Parse(args[1])); }
            finally { monitor.StopMonitoring(); }
        }
        return 0;
    }
}

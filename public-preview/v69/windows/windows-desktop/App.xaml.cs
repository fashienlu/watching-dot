using Microsoft.UI.Xaml;
using System;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
namespace WatchingDot;

public partial class App : Application
{
    private MainWindow? window;
    private readonly DesktopSession session=new();
    public App()
    {
        StartupTrace.Mark("app-constructor");
        // Start the owned backend on the application lifecycle, before XAML loading or
        // window activation. The GUI's status call shares DesktopSession's serialization gate.
        _=Task.Run(async()=>{
            try {
                StartupTrace.Mark("application-session-start");
                var reply=await session.SendAsync(new {op="status"});
                StartupTrace.Mark("application-session-result ok="+reply.Ok+" backendPid="+reply.BackendPid);
            } catch(Exception error) { StartupTrace.Mark("application-session-failure "+error.GetType().Name); }
        });
        InitializeComponent();
        StartupTrace.Mark("app-initialized");
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        StartupTrace.Mark("application-launched");
        try{window = new MainWindow(session);}catch(Exception e) when(Environment.GetCommandLineArgs().Contains("--verify-proxy-ingress-offscreen")){File.WriteAllText(Path.Combine(AppContext.BaseDirectory,"capture-failure.txt"),e.ToString());_ = session.DisposeAsync();Environment.Exit(2);return;}
        if(Environment.GetCommandLineArgs().Contains("--verify-proxy-ingress-offscreen")){try{window.ShowOffscreenIngressQa();}catch(Exception e){File.WriteAllText(Path.Combine(AppContext.BaseDirectory,"capture-failure.txt"),e.Message);Environment.Exit(2);}}else window.Activate();
        StartupTrace.Mark("window-activated");
    }
}

internal static class StartupTrace
{
    private static readonly object Sync=new();
    internal static void Mark(string stage)
    {
        try {
            bool diagnostic=Environment.GetCommandLineArgs().Any(a=>a is "--verify-desktop" or "--startup-diagnostics" or "--verify-proxy-ingress-offscreen");
            string directory=diagnostic?AppContext.BaseDirectory:Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"WatchingDotPublic","logs");
            Directory.CreateDirectory(directory);
            string file=Path.Combine(directory,diagnostic?"startup.diag":"startup-"+Environment.ProcessId+".log");
            lock(Sync) File.AppendAllText(file,DateTimeOffset.Now.ToString("O")+" "+stage+"\n");
        } catch { /* Diagnostics never block backend startup. */ }
    }
}


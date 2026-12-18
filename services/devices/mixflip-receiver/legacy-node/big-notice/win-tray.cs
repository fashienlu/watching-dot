using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Text;
using System.Web.Script.Serialization;
using System.Windows.Forms;

internal static class MixFlipTray {
 [STAThread]
 public static int Main(string[] args) {
  try {
   if(args.Length!=0)return 2;
   if(Process.GetCurrentProcess().SessionId==0){Console.WriteLine("suppressed");return 0;}
   string line=Console.ReadLine();if(line==null||line.Length>8192)return 2;
   var values=new JavaScriptSerializer().Deserialize<Dictionary<string,string>>(new UTF8Encoding(false,true).GetString(Convert.FromBase64String(line)));
   string title,body,app;
   if(values==null||values.Count!=4||!values.TryGetValue("appId",out app)||app!="MixFlip.Companion.Notices"||
      !values.TryGetValue("title",out title)||string.IsNullOrWhiteSpace(title)||!values.TryGetValue("body",out body)||string.IsNullOrWhiteSpace(body))return 2;
   bool shown=false;
   Application.EnableVisualStyles();
   using(var context=new ApplicationContext())
   using(var icon=new NotifyIcon())
   using(var deadline=new Timer())
   using(var hold=new Timer()) {
    icon.Icon=SystemIcons.Information;
    icon.Text="MixFlip Companion";
    icon.BalloonTipTitle=Short(title,63);
    icon.BalloonTipText=Short(body,255);
    icon.BalloonTipIcon=ToolTipIcon.Info;
    deadline.Interval=5000;
    hold.Interval=2500;
    deadline.Tick+=(sender,e)=>{deadline.Stop();context.ExitThread();};
    hold.Tick+=(sender,e)=>{hold.Stop();context.ExitThread();};
    icon.BalloonTipShown+=(sender,e)=>{if(shown)return;shown=true;deadline.Stop();hold.Start();};
    icon.Visible=true;deadline.Start();icon.ShowBalloonTip(4000);
    Application.Run(context);
    icon.Visible=false;
   }
   Console.WriteLine(shown?"tray_displayed":"unknown");
   return 0;
  }catch(Exception e){Console.WriteLine("failed");Console.Error.WriteLine(e.GetType().Name+" "+e.HResult.ToString("X8"));return 1;}
 }
 static string Short(string s,int max){if(s.Length<=max)return s;int n=max-1;if(n>0&&Char.IsHighSurrogate(s[n-1]))n--;return s.Substring(0,n)+"\u2026";}
}
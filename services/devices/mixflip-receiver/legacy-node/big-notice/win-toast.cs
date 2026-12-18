using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO; using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Web.Script.Serialization;
using Windows.Data.Xml.Dom;
using Windows.UI.Notifications;

internal static class MixFlipToast {
 private const string AppId="MixFlip.Companion.Notices";
 private const string Group="MixFlip";
 [DllImport("shell32.dll", CharSet=CharSet.Unicode, PreserveSig=true)] static extern int SetCurrentProcessExplicitAppUserModelID(string appId);
 private static readonly Regex TagRule=new Regex("^[0-9a-f]{16}$",RegexOptions.CultureInvariant);
 [STAThread]
 public static int Main(string[] args) {
  try {
   if(Process.GetCurrentProcess().SessionId==0){Console.WriteLine("suppressed");return 0;}
   Marshal.ThrowExceptionForHR(SetCurrentProcessExplicitAppUserModelID(AppId));
   if(args.Length==1 && args[0]=="settings"){Process.Start(new ProcessStartInfo("ms-settings:notifications"){UseShellExecute=true});return 0;}
   if(args.Length==2 && args[0]=="remove-fixture" && TagRule.IsMatch(args[1])){
     ToastNotificationManager.History.Remove(args[1],Group,AppId);return 0;
   }
   if(args.Length!=0)throw new ArgumentException();
   string line=Console.ReadLine();
   if(line==null||line.Length>8192)throw new ArgumentException();
   string json=new UTF8Encoding(false,true).GetString(Convert.FromBase64String(line));
   var p=new JavaScriptSerializer().Deserialize<Dictionary<string,string>>(json);
   string title,body,tag,appId;
   if(p==null||p.Count!=4||!p.TryGetValue("title",out title)||!p.TryGetValue("body",out body)
      ||!p.TryGetValue("tag",out tag)||!p.TryGetValue("appId",out appId)
      ||appId!=AppId||tag==null||!TagRule.IsMatch(tag)||title==null||body==null)throw new ArgumentException();
   var notifier=ToastNotificationManager.CreateToastNotifier(AppId);
   if(notifier.Setting!=NotificationSetting.Enabled){Console.WriteLine("suppressed");return 0;}
   var xml=new XmlDocument();
   xml.LoadXml("<toast><visual><binding template=\"ToastGeneric\"><text/><text/></binding></visual></toast>");
   var texts=xml.GetElementsByTagName("text");
   texts.Item(0).InnerText=title;texts.Item(1).InnerText=body;
   var toast=new ToastNotification(xml){Tag=tag,Group=Group};
   notifier.Show(toast);
   for(int n=0;n<12;n++){
    foreach(var x in ToastNotificationManager.History.GetHistory(AppId))
      if(x.Tag==tag && x.Group==Group){Console.WriteLine("accepted_by_windows");return 0;}
    Thread.Sleep(150);
   }
   Console.WriteLine("unknown");return 0;
  }catch(Exception x){
   Console.WriteLine("failed");
   Console.Error.WriteLine(x.GetType().Name+" "+x.HResult.ToString("X8")+" "+x.Message+" "+x.StackTrace);
   return 1;
  }
 }
}
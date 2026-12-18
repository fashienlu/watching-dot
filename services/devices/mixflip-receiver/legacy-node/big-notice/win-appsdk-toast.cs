using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Security;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Web.Script.Serialization;
using Microsoft.Windows.AppNotifications;

internal static class MixFlipToast {
 const string AppId="MixFlip.Companion.Notices", Group="MixFlip";
 [DllImport("kernelbase.dll",CharSet=CharSet.Unicode,ExactSpelling=true)]static extern int TryCreatePackageDependency(IntPtr user,string package,ulong minVersion,uint arches,uint lifetimeKind,string artifact,uint flags,out IntPtr id);
 [DllImport("kernelbase.dll",CharSet=CharSet.Unicode,ExactSpelling=true)]static extern int AddPackageDependency(string id,int rank,uint flags,out IntPtr context,out IntPtr packageFullName);
 [DllImport("kernelbase.dll",ExactSpelling=true)]static extern void RemovePackageDependency(IntPtr context);
 [DllImport("kernel32.dll",ExactSpelling=true)]static extern IntPtr GetProcessHeap();
 [DllImport("kernel32.dll",ExactSpelling=true)]static extern bool HeapFree(IntPtr heap,uint flags,IntPtr obj);
 [DllImport("shell32.dll",CharSet=CharSet.Unicode,ExactSpelling=true,PreserveSig=true)]static extern int SetCurrentProcessExplicitAppUserModelID(string appId);
 static bool ValidTag(string s){return s!=null&&Regex.IsMatch(s,"^[0-9a-f]{16}$",RegexOptions.CultureInvariant);}
 [MTAThread]
 public static int Main(string[] args){
  IntPtr id=IntPtr.Zero,context=IntPtr.Zero,pkg=IntPtr.Zero;
  try {
   if(Process.GetCurrentProcess().SessionId==0){Console.WriteLine("suppressed");return 0;}
   if(args.Length==1&&args[0]=="settings"){Process.Start(new ProcessStartInfo("ms-settings:notifications"){UseShellExecute=true});return 0;}
   // Activations are ignored: this app has no notification click commands or arguments.
   if(args.Length!=0 && !(args.Length==2&&args[0]=="remove-fixture"&&ValidTag(args[1])))return 0;
   Marshal.ThrowExceptionForHR(SetCurrentProcessExplicitAppUserModelID(AppId));
   Marshal.ThrowExceptionForHR(TryCreatePackageDependency(IntPtr.Zero,"Microsoft.WindowsAppRuntime.1.8_8wekyb3d8bbwe",0,0,0,null,0,out id));
   Marshal.ThrowExceptionForHR(AddPackageDependency(Marshal.PtrToStringUni(id),0,0,out context,out pkg));
   return Work(args);
  }catch(Exception x) {
   Console.WriteLine("failed");Console.Error.WriteLine(x.GetType().Name+" "+x.HResult.ToString("X8")+" "+x.StackTrace);return 1;
  }finally{
   if(context!=IntPtr.Zero)RemovePackageDependency(context);
   if(id!=IntPtr.Zero)HeapFree(GetProcessHeap(),0,id);
   if(pkg!=IntPtr.Zero)HeapFree(GetProcessHeap(),0,pkg);
  }
 }
 [MethodImpl(MethodImplOptions.NoInlining)]
 static int Work(string[] args) {
  var manager=AppNotificationManager.Default;
  if(args.Length==2){
   manager.RemoveByTagAndGroupAsync(args[1],Group).AsTask().GetAwaiter().GetResult();
   manager.UnregisterAll();
   return 0;
  }
  string line=Console.ReadLine();if(line==null||line.Length>8192)throw new ArgumentException();
  string json=new UTF8Encoding(false,true).GetString(Convert.FromBase64String(line));
  var p=new JavaScriptSerializer().Deserialize<Dictionary<string,string>>(json);
  string title,body,tag,appId;
  if(p==null||p.Count!=4||!p.TryGetValue("title",out title)||!p.TryGetValue("body",out body)
      ||!p.TryGetValue("tag",out tag)||!p.TryGetValue("appId",out appId)
      ||appId!=AppId||!ValidTag(tag)||title==null||body==null)throw new ArgumentException();
  manager.Register();
  try {
   if(manager.Setting!=AppNotificationSetting.Enabled){Console.WriteLine("suppressed");return 0;}
   var xml="<toast><visual><binding template=\"ToastGeneric\"><text>"+SecurityElement.Escape(title)+"</text><text>"+SecurityElement.Escape(body)+"</text></binding></visual></toast>";
   var n=new AppNotification(xml){Tag=tag,Group=Group};
   manager.Show(n);
   for(int j=0;j<12;j++){
    foreach(var shown in manager.GetAllAsync().AsTask().GetAwaiter().GetResult())
     if(shown.Tag==tag&&shown.Group==Group){Console.WriteLine("accepted_by_windows");return 0;}
    Thread.Sleep(150);
   }
   Console.WriteLine("unknown");return 0;
  }finally{manager.Unregister();}
 }
}
using System;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
namespace WatchingDot;
internal static class NativePanelTheme
{
    internal static T Attach<T>(T control) where T:Control
    {
        static SolidColorBrush Gray(byte v)=>new(Windows.UI.Color.FromArgb(255,v,v,v));
        void Paint(){
            bool dark=control.ActualTheme==ElementTheme.Dark;
            var ink=Gray(dark?(byte)240:(byte)20);var fill=Gray(dark?(byte)37:(byte)245);var border=Gray(dark?(byte)119:(byte)190);
            control.Foreground=ink;control.Background=fill;control.BorderBrush=border;
            foreach(var name in new[]{"Button","ComboBox","TextControl","ExpanderHeader","Expander","ToggleButton","NumberBox"}){
                control.Resources[name+"Background"]=fill;
                control.Resources[name+"Foreground"]=ink;
                control.Resources[name+"BorderBrush"]=border;
                foreach(var state in new[]{"PointerOver","Pressed","Focused","Checked","Selected"}){
                    control.Resources[name+"Background"+state]=Gray(dark?(byte)32:(byte)230);
                    control.Resources[name+"Foreground"+state]=ink;
                    control.Resources[name+"BorderBrush"+state]=border;
                }
                control.Resources[name+"BackgroundDisabled"]=Gray(dark?(byte)10:(byte)235);
                control.Resources[name+"ForegroundDisabled"]=Gray(dark?(byte)110:(byte)140);
            }
        }
        control.Loaded+=(_,_)=>Paint();control.ActualThemeChanged+=(_,_)=>Paint();Paint();
        return control;
    }
}


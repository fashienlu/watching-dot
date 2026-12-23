import {useEffect,useState} from 'react'
export type ThemeMode='system'|'light'|'dark'
export function asThemeMode(value:unknown):ThemeMode{return value==='light'||value==='dark'?value:'system'}
export function themeIsDark(mode:ThemeMode,systemDark:boolean){return mode==='dark'||(mode==='system'&&systemDark)}
export function loadTheme():ThemeMode{try{return asThemeMode(localStorage.getItem('wd.theme'))}catch{return 'system'}}
export function applyTheme(mode:ThemeMode,dark:boolean){
 document.documentElement.dataset.wdTheme=dark?'dark':'light';document.documentElement.classList.toggle('dark',dark)
 try{localStorage.setItem('wd.theme',mode)}catch{}
 window.dispatchEvent(new Event('wd-theme'))
}
export function useDarkTheme(){
 const [dark,setDark]=useState(()=>document.documentElement.dataset.wdTheme==='dark'||(!document.documentElement.dataset.wdTheme&&matchMedia('(prefers-color-scheme: dark)').matches))
 useEffect(()=>{const update=()=>setDark(document.documentElement.dataset.wdTheme==='dark');window.addEventListener('wd-theme',update);return()=>window.removeEventListener('wd-theme',update)},[])
 return dark
}

import { defineConfig } from 'vite'
import tailwindcss from '@tailwindcss/vite'
export default defineConfig({ base:process.env.WD_WEB_BASE || "/", plugins:[tailwindcss()], resolve:{alias:{'@':new URL('./src',import.meta.url).pathname.replace(/^\/([A-Za-z]:)/,'$1')}}})

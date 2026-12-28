import { defineConfig } from 'vite'
import tailwindcss from '@tailwindcss/vite'
export default defineConfig({ base:"/react/", plugins:[tailwindcss()], resolve:{alias:{'@':new URL('./src',import.meta.url).pathname.replace(/^\/([A-Za-z]:)/,'$1')}}})

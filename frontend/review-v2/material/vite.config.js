
import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';
export default defineConfig({base:'/console-ui/',plugins:[vue({template:{compilerOptions:{isCustomElement:t=>t.startsWith('mdui-')}}})],build:{emptyOutDir:false,sourcemap:false,target:'es2022'}});

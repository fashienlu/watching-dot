
import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';
export default defineConfig({base:'/console-ui/',plugins:[vue()],build:{emptyOutDir:false,sourcemap:false,target:'es2022'}});

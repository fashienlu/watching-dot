
import {createApp} from 'vue';
import {ElAlert,ElAside,ElButton,ElButtonGroup,ElCard,ElConfigProvider,ElContainer,ElDivider,ElDrawer,ElEmpty,ElForm,ElFormItem,ElHeader,ElIcon,ElInput,ElMain,ElMenu,ElMenuItem,ElOption,ElPagination,ElRadioButton,ElRadioGroup,ElSelect,ElStatistic,ElSwitch,ElTable,ElTableColumn,ElTag,ElTree,ElDropdown,ElDropdownMenu,ElDropdownItem,ElTimeline,ElTimelineItem} from 'element-plus';
import 'element-plus/dist/index.css';
import 'element-plus/theme-chalk/dark/css-vars.css';
import './theme.css';
import './astra.css';
import App from './App.vue';
const app=createApp(App);
const components={ElAlert,ElAside,ElButton,ElButtonGroup,ElCard,ElConfigProvider,ElContainer,ElDivider,ElDrawer,ElEmpty,ElForm,ElFormItem,ElHeader,ElIcon,ElInput,ElMain,ElMenu,ElMenuItem,ElOption,ElPagination,ElRadioButton,ElRadioGroup,ElSelect,ElStatistic,ElSwitch,ElTable,ElTableColumn,ElTag,ElTree,ElDropdown,ElDropdownMenu,ElDropdownItem,ElTimeline,ElTimelineItem};
for (const [name,comp] of Object.entries(components))app.component(name,comp);
app.mount('#app');

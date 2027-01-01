/** 仅加载 Studio 本地视图，不启动 Tauri、更新器、统计或预览数据。 */
import "@fontsource-variable/geist";
import "@fontsource-variable/geist-mono";
import "../src/styles/main.css";
import { createApp } from "vue";
import Studio from "./Studio.vue";

createApp(Studio).mount("#app");

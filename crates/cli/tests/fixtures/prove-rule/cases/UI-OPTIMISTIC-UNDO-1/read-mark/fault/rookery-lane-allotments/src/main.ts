import { createPinia } from "pinia";
import { createApp } from "vue";

import NoticeBoard from "./views/NoticeBoard.vue";

createApp(NoticeBoard).use(createPinia()).mount("#app");

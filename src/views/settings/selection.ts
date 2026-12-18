import { ref } from "vue";
import type { SourceId } from "../../bridge/contract";
export const requestedSource=ref<SourceId|null>(null);

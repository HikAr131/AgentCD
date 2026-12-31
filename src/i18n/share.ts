import { computed } from "vue";
import { locale } from "./index";

const zh = {
  requestsOnly: "部分记录只有请求次数，未计入 Token 总量。", known: "已记录",
  preparing: "正在生成预览…", measuredBy: "由 AgentCD 统计", equiv: "API 等值", exact: "共 {n} 个 token",
  award: { day: "当日 MVP", week: "当周 MVP", month: "当月 MVP", year: "年度 MVP", career: "生涯 MVP" },
  agentUsage: "各 Agent 用量", modelUsage: "各模型输出",
  title: "分享战绩", kinds: { day: "日报", week: "周报", month: "月报", year: "年报", career: "生涯纪录" },
  prev: "上一期", next: "下一期", close: "关闭", period: "统计周期", all: "所有来源", source: "来源",
  refresh: "重新读取", shuffle: "换个称号", cost: "显示估算费用", save: "另存为…", copy: "复制图片", share: "分享…",
  loading: "正在读取本机用量…", empty: "这段时间没有用量记录", missing: "未找到用量记录",
  tryEarlier: "可以查看其他日期或切换来源。", retry: "重试", failed: "无法读取用量记录", copied: "图片已复制", saved: "图片已保存",
  subtotal: "API 等值小计", partialPricing: "仅计入可估算的记录，实际费用以账单为准。",
  unavailable: "这段时间没有可显示的估算费用。", partial: "部分记录仍在写入或无法读取，统计可能不完整。",
  private: "仅统计已启用来源的本机记录，有 Agent Speed 历史时优先用于往期。图片不含项目名称或对话内容。", pricing: "按 API 价格估算，实际费用以账单为准。",
  exportError: "无法导出图片，请重试或选择其他方式。", unknown: "未知模型", others: "其他", total: "总用量",
  estimated: "预估费用", requests: "请求次数", active: "活跃天数", output: "输出", input: "输入",
  speed: "平均输出速度", models: "按模型 · 输出", sources: "按来源 · 用量", today: "回到本期", preview: "战绩预览",
};
const en: typeof zh = {
  requestsOnly: "Some records have request counts only. Their tokens are missing from the total.", known: "Recorded",
  preparing: "Preparing preview…", measuredBy: "Measured by AgentCD", equiv: "API value", exact: "{n} tokens",
  award: { day: "Daily MVP", week: "Weekly MVP", month: "Monthly MVP", year: "Yearly MVP", career: "Career MVP" },
  agentUsage: "Usage by agent", modelUsage: "Output by model",
  title: "Share Your Stats", kinds: { day: "Daily", week: "Weekly", month: "Monthly", year: "Yearly", career: "Career" },
  prev: "Previous period", next: "Next period", close: "Close", period: "Period", all: "All sources", source: "Source",
  refresh: "Reload usage", shuffle: "Shuffle title", cost: "Show estimated cost", save: "Save as…", copy: "Copy image", share: "Share…",
  loading: "Reading local usage…", empty: "No usage in this period", missing: "No usage found",
  tryEarlier: "Try a different date or source.", retry: "Retry", failed: "Couldn’t read usage", copied: "Image copied", saved: "Image saved",
  subtotal: "API subtotal", partialPricing: "Only priced usage is included. Actual charges may vary.",
  unavailable: "No estimated costs to show for this period.", partial: "Some records are pending or unreadable. Totals may be incomplete.",
  private: "Uses local records for enabled sources, preferring Agent Speed history for past days. No project names or chats appear in the image.", pricing: "Estimated at API rates. Actual charges may vary.",
  exportError: "Couldn’t export the image. Try again or choose another option.", unknown: "Unknown model", others: "Other", total: "Total usage",
  estimated: "Est. cost", requests: "Requests", active: "Active days", output: "Output", input: "Input",
  speed: "Avg. output speed", models: "Output by model", sources: "Usage by source", today: "Current period", preview: "Stats preview",
};
export const shareText = computed(() => locale.value === "en" ? en : zh);
export type ShareText = typeof zh;

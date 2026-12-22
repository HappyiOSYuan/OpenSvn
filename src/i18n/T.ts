// A sentence with components, bold text or links in it, translated as one:
//   <T k="把 {app} 拖进应用程序"><template #app><b>OpenSvn</b></template></T>
// Placeholders with a slot show the slot, the others are filled from `params`.
import { defineComponent, type PropType, type VNodeChild } from "vue";
import { t } from "./index";

export const T = defineComponent({
  name: "T",
  props: {
    k: { type: String, required: true },
    ctx: { type: String, default: undefined },
    params: { type: Object as PropType<Record<string, string | number>>, default: undefined },
  },
  setup(props, { slots }) {
    return () => {
      const text = t(props.k, props.ctx === undefined ? props.params : { ...props.params, ctx: props.ctx });
      // Odd items of the split are placeholder names.
      return text.split(/\{([A-Za-z_]\w*)\}/).map((part, i): VNodeChild => (i % 2 ? (slots[part]?.() ?? `{${part}}`) : part));
    };
  },
});

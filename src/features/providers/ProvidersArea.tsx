import { AreaFrame } from "@/app/AreaFrame";
import { getArea } from "@/app/areas";
import { NotYetAvailable } from "@/app/NotYetAvailable";

export function ProvidersArea() {
  const area = getArea("providers");
  return (
    <AreaFrame area={area}>
      <NotYetAvailable
        icon={area.icon}
        title="Providers and models"
        milestone="M2"
        description="Connect hosted, local or custom model providers. API keys are kept in your operating system's credential store, never in Relay's database."
        planned={[
          "Anthropic, OpenAI, Gemini, DeepSeek, OpenRouter, Ollama",
          "Any OpenAI-compatible endpoint",
          "Model discovery, or manual registration with explicit capabilities",
          "Default models for chat, agent and utility tasks",
        ]}
      />
    </AreaFrame>
  );
}

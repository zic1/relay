import { AreaFrame } from "@/app/AreaFrame";
import { getArea } from "@/app/areas";
import { NotYetAvailable } from "@/app/NotYetAvailable";

export function AgentArea() {
  const area = getArea("agent");
  return (
    <AreaFrame area={area}>
      <NotYetAvailable
        icon={area.icon}
        title="Agent mode"
        milestone="M5"
        description="Let a tool-capable model read, edit and test your project. You approve every command and edit before it runs."
        planned={[
          "Powered by the OpenCode engine, running locally under Relay's control",
          "Commands shown verbatim and run only after approval",
          "Edits arrive as change sets for review",
          "Full log of every action the agent takes",
        ]}
      />
    </AreaFrame>
  );
}

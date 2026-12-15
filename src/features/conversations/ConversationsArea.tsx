import { AreaFrame } from "@/app/AreaFrame";
import { getArea } from "@/app/areas";
import { NotYetAvailable } from "@/app/NotYetAvailable";

export function ConversationsArea() {
  const area = getArea("conversations");
  return (
    <AreaFrame area={area}>
      <NotYetAvailable
        icon={area.icon}
        title="Conversations"
        milestone="M4"
        description="Chat with any connected model about your project. History is stored locally."
        planned={[
          "Multiple sessions per workspace, persisted locally",
          "Streaming responses where the model supports them",
          "Attach files from the workspace as context",
          "Switch models per session, limited to what each model can do",
        ]}
      />
    </AreaFrame>
  );
}

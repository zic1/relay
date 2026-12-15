import { AreaFrame } from "@/app/AreaFrame";
import { getArea } from "@/app/areas";
import { NotYetAvailable } from "@/app/NotYetAvailable";

export function ReviewArea() {
  const area = getArea("review");
  return (
    <AreaFrame area={area}>
      <NotYetAvailable
        icon={area.icon}
        title="Change review"
        milestone="M8"
        description="See exactly what changed: from the agent, or in your Git working tree."
        planned={[
          "Unified and side-by-side diffs",
          "Accept or reject per file and per hunk",
          "Changes grouped by agent turn",
        ]}
      />
    </AreaFrame>
  );
}

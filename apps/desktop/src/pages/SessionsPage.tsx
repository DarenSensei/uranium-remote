import { EmptyState } from "../components/EmptyState";
import { PageHeader } from "../layout/AppShell";

export function SessionsPage() {
  return (
    <>
      <PageHeader title="Sessions" description="History of remote-support sessions on this computer." />
      <EmptyState
        title="No sessions yet"
        body="Start a session from the Devices page. Every request, approval, denial and disconnect is recorded in this PC's audit log; a history view comes in a later release."
      />
    </>
  );
}

import { EmptyState } from "../components/EmptyState";
import { PageHeader } from "../layout/AppShell";

export function SessionsPage() {
  return (
    <>
      <PageHeader title="Sessions" description="History of remote-support sessions on this computer." />
      <EmptyState
        title="No sessions yet"
        body="When remote sessions are available, every request, approval, rejection and disconnect will be recorded here."
      />
    </>
  );
}

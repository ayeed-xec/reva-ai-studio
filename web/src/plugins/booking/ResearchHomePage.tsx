import { HolderDeskScreen } from './HolderDeskScreen';

export default function ResearchHomePage() {
  return (
    <HolderDeskScreen
      pool="researcher"
      title="Research home"
      subtitle="See which research slices are free now and book one for an interactive session."
      showSlices
    />
  );
}

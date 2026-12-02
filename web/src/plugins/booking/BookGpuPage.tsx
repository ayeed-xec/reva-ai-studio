import { HolderDeskScreen } from './HolderDeskScreen';

export default function BookGpuPage() {
  return (
    <HolderDeskScreen
      pool="student"
      title="Book GPU time"
      subtitle="Your labs already include shared GPU inference. Book a private GPU slice only for approved project work."
      showSlices={false}
    />
  );
}

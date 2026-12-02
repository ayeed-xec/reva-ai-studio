import { HolderDeskScreen } from './HolderDeskScreen';

export default function BookGpuPage() {
  return (
    <HolderDeskScreen
      pool="student"
      title="Book a GPU"
      subtitle="You do not need to book a GPU for lab notebooks; the class model is shared. Book a private GPU share only for approved project work. You do not need an access key: the studio signs you in automatically."
      showSlices={false}
    />
  );
}
